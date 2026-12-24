// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The worker thread of the rack: it reads a block from each input, mixes it and writes the four bus flows.
//!
//! Why a separate file: the thread is one job, apart from the API (Application Programming Interface, lib.rs) and the mixer (automix.rs). lib.rs starts
//! `worker` from `start`.

use crate::automix::decibels_to_gain;
use crate::{bus_flow, bus_label, out_gain, pilot_block, pilot_flow, rack, Rack, Setup, BUSES, DUCKER, INPUTS, NAMES, RATE, FLOW_REVISION, SENS_RANGE, WEIGHT_RANGE};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
use wbs_rackio::lead::Lead;
use wbs_rackio::pace::{loud_slice, Pace, MIXER_REST};
use wbs_rackio::{lock, peaks, Reader, MAX_BLOCK, MAX_CHANNELS, RING_S};

/// One input of the worker: its flow and the read position.
struct InputReader {
    source: String,
    reader: Option<Reader>,
    cursor: usize,
}

impl InputReader {
    /// Makes an input for the flow `src`, not open yet.
    fn new(flow_id: &str) -> InputReader {
        InputReader { source: flow_id.to_string(), reader: None, cursor: 0 }
    }
    /// Tells if the engine made this flow again. Then the reader holds the old flow and must let it go
    /// (see Faders.WBSps.ca In::replaced).
    ///
    /// Why: without this, the input reads a dead flow and stays silent.
    fn replaced(&self) -> bool {
        match &self.reader {
            Some(Reader::Own(flow)) => engine().flow(&self.source).is_none_or(|current| !Arc::ptr_eq(&current, flow)),
            _ => false,
        }
    }
    /// Gives the number of new frames (maximum MAX_BLOCK). When the reader is too far behind, it jumps ahead.
    ///
    /// Why: the worker reads only what came since the last block. A closed flow lets the reader go.
    fn available(&mut self) -> usize {
        let Some(reader) = &self.reader else { return 0 };
        let Some(head) = reader.head() else {
            self.reader = None;
            return 0;
        };
        let ring_length = reader.len().max(1);
        let mut available = (head + ring_length - self.cursor) % ring_length;
        if available > MAX_BLOCK {
            self.cursor = (head + ring_length - MAX_BLOCK) % ring_length;
            available = MAX_BLOCK;
        }
        available
    }
    /// Lets all but the newest `n` frames go. Why: what waited in an input while it was not the clock is old audio.
    fn keep(&mut self, newest: usize) {
        if let Some((head, ring_length)) = self.reader.as_ref().and_then(|reader| reader.head().map(|head| (head, reader.len().max(1)))) {
            self.cursor = (head + ring_length - newest.min(ring_length)) % ring_length;
        }
    }
    /// Reads `n` frames of the first channel. Adds zeros when the input has fewer frames.
    ///
    /// Why: the mixer needs one block of the same length from each input.
    fn take(&mut self, frame_count: usize) -> Vec<f64> {
        if self.replaced() {
            self.reader = None;
            return Vec::new();
        }
        let available = self.available().min(frame_count);
        let Some(reader) = &self.reader else { return Vec::new() };
        let ring_length = reader.len().max(1);
        let channels = reader.read(self.cursor, available);
        self.cursor = (self.cursor + available) % ring_length;
        let mut samples: Vec<f64> = channels.into_iter().next().unwrap_or_default().into_iter().map(f64::from).collect();
        samples.resize(frame_count, 0.0);
        samples
    }
}

/// Makes the four bus flows (wbs-a566-bus1 … 4) once, and gives them.
///
/// Why: the router and the receivers need the bus flows before audio comes.
fn ensure_outputs() -> Vec<Arc<MxlFlow>> {
    let mut rack_state = lock(rack());
    if rack_state.outputs.len() == BUSES {
        return rack_state.outputs.clone();
    }
    let mxl_engine = engine();
    rack_state.outputs = (0..BUSES)
        .map(|bus_index| {
            let (id, label) = (bus_flow(bus_index), bus_label(bus_index));
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shm_base_dir(), &mxl_engine.domain_id(), &id, &label, RATE, 1, RATE as usize * RING_S, 256, "rack"));
            wbs_mxl::register_flow(flow.clone());
            wbs_log::info("a566", &format!("writing {id} ({label})"));
            flow
        })
        .collect();
    rack_state.outputs.clone()
}

/// Makes the eight pilot tone flows (wbs-a566-pilot1 … 8), and gives them.
fn make_pilots() -> Vec<Arc<MxlFlow>> {
    let mxl_engine = engine();
    (0..INPUTS)
        .map(|input_index| {
            let (id, label) = (pilot_flow(input_index), format!("D4N {} PILOT", NAMES[input_index]));
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shm_base_dir(), &mxl_engine.domain_id(), &id, &label, RATE, 1, RATE as usize * RING_S, 256, "rack"));
            wbs_mxl::register_flow(flow.clone());
            flow
        })
        .collect()
}

/// Gives the frames to mix now (0: wait): an input that gives frames in real time is the clock, else the wall clock
/// (wbs_rackio lead.rs).
///
/// Why: the first open input was the clock. When it was fed by the A566's own output, the mixer waited for itself for good
/// (Ward-Beck-Audio-Tap#52).
fn frames(readers: &mut [InputReader], lead: &mut Lead, now: Instant) -> usize {
    let avail: Vec<Option<usize>> = readers.iter_mut().map(|reader| if reader.reader.is_some() { Some(reader.available()) } else { None }).collect();
    let was = lead.at();
    let frame_count = lead.frames(&avail, MAX_BLOCK, now);
    if let Some(clock_index) = lead.at().filter(|_| lead.at() != was) {
        readers[clock_index].keep(frame_count);
    }
    frame_count
}

/// Runs the rack: opens the inputs, reads a block from each, mixes it and writes the four buses. It never returns.
///
/// Why: the mix must run all the time, also while no face shows it. An input that gives frames in real
/// time is the clock; without one, the wall clock is the clock (`frames`).
pub(crate) fn worker() {
    let mut seen_revision = u64::MAX;
    let mut readers: Vec<InputReader> = (0..INPUTS).map(|_| InputReader::new("")).collect();
    let mut tries = Instant::now() - Duration::from_secs(10);
    let mut lead = Lead::new(RATE, Instant::now());
    // The pace: 2 milliseconds (5 milliseconds on the wall clock) while sound comes in or goes out, 20 milliseconds once all was silent for 4 s
    // (Ward-Beck-Audio-Tap#38). Why: with nothing routed the automixer mixed silence 200 times a second.
    let mut pace = Pace::new(Instant::now(), Duration::from_millis(2), MIXER_REST);
    let mut go = [1.0; BUSES];
    let outputs = ensure_outputs();
    let pilots = make_pilots();
    let mut pilot_gains = [0.0; INPUTS];
    let mut pilot_frame = 0u64;
    loop {
        let now_revision = FLOW_REVISION.load(Ordering::Acquire);
        if now_revision != seen_revision {
            seen_revision = now_revision;
            pace.wake(Instant::now()); // a change by the user runs at the short pace at once
            let want: Vec<String> = lock(rack()).inputs.iter().map(|input| input.flow.clone()).collect();
            for (reader, wanted) in readers.iter_mut().zip(&want) {
                if reader.source != *wanted {
                    *reader = InputReader::new(wanted);
                }
            }
            tries = Instant::now() - Duration::from_secs(10);
            if want.iter().all(String::is_empty) {
                lock(rack()).error.clear();
            }
        }
        for reader in readers.iter_mut() {
            if reader.replaced() {
                *reader = InputReader::new(&reader.source.clone());
                tries = Instant::now() - Duration::from_secs(10);
            }
        }
        if readers.iter().any(|reader| !reader.source.is_empty() && reader.reader.is_none()) && tries.elapsed() >= Duration::from_secs(1) {
            tries = Instant::now();
            let mut why: Vec<String> = Vec::new();
            for (input_index, reader) in readers.iter_mut().enumerate() {
                if reader.source.is_empty() || reader.reader.is_some() {
                    continue;
                }
                match Reader::open(&reader.source) {
                    Some(opened) if (1..=MAX_CHANNELS).contains(&opened.channels()) => {
                        if opened.rate() != RATE {
                            why.push(format!("{}: {} Hz (the bucket runs at 48 kHz)", NAMES[input_index], opened.rate()));
                        }
                        reader.cursor = opened.head().unwrap_or(0);
                        lock(rack()).inputs[input_index].label = opened.label();
                        reader.reader = Some(opened);
                    }
                    Some(opened) => why.push(format!("{}: {} channels (1 … {MAX_CHANNELS})", NAMES[input_index], opened.channels())),
                    None => why.push(format!("{}: {} not found", NAMES[input_index], reader.source)),
                }
            }
            lock(rack()).error = why.join("; ");
        } else if readers.iter().all(|reader| reader.source.is_empty() || reader.reader.is_some()) {
            let mut rack_state = lock(rack());
            if !rack_state.error.is_empty() && !rack_state.error.contains("Hz") {
                rack_state.error.clear();
            }
        }
        let frame_count = frames(&mut readers, &mut lead, Instant::now());
        if frame_count == 0 {
            std::thread::sleep(if pace.resting(Instant::now()) { MIXER_REST } else { Duration::from_millis(5) });
            continue;
        }
        let raw: Vec<Vec<f64>> = readers.iter_mut().map(|reader| if reader.reader.is_some() { reader.take(frame_count) } else { Vec::new() }).collect();
        let heard_in = raw.iter().any(|block| loud_slice(block));
        let mut mixed = vec![vec![0.0; frame_count]; BUSES];
        let pilot_targets: [f64; INPUTS];
        {
            let mut rack_state = lock(rack());
            let Rack { inputs, mix, hold, output_decibels: out_db, out_peak, gated, gate_off_decibels: gate_off_db, .. } = &mut *rack_state;
            // SENSITIVITY, ramped across the block. The meter of each input reads after it.
            let trimmed: Vec<Vec<f64>> = raw
                .into_iter()
                .zip(inputs.iter_mut())
                .map(|(block, input)| {
                    if block.is_empty() {
                        input.peak.clear();
                        return block;
                    }
                    let (gain_start, gain_end) = (input.sensitivity_gain, decibels_to_gain(input.sensitivity_decibels.clamp(SENS_RANGE[0], SENS_RANGE[1])));
                    input.sensitivity_gain = gain_end;
                    let trimmed_block: Vec<f64> = block.iter().enumerate().map(|(frame_index, sample)| sample * (gain_start + (gain_end - gain_start) * (frame_index + 1) as f64 / frame_count as f64)).collect();
                    peaks(&[trimmed_block.iter().map(|sample| *sample as f32).collect()], &mut input.peak);
                    trimmed_block
                })
                .collect();
            let setup = Setup {
                weight: std::array::from_fn(|input_index| decibels_to_gain(inputs[input_index].weight_decibels.clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]))),
                focus: std::array::from_fn(|input_index| inputs[input_index].focus),
                mode: std::array::from_fn(|input_index| inputs[input_index].mode()),
                group: std::array::from_fn(|input_index| inputs[input_index].group.min(DUCKER)),
                duck_decibels: std::array::from_fn(|input_index| inputs[input_index].duck_decibels),
                assign: std::array::from_fn(|input_index| inputs[input_index].buses),
                gated: *gated,
                gate_off_decibels: *gate_off_db,
            };
            mix.mix(&trimmed, &setup, *hold, &mut mixed);
            // an input that is off or has no audio has a silent pilot, whatever gain it held
            pilot_targets = std::array::from_fn(|input_index| if inputs[input_index].mute || trimmed[input_index].is_empty() { 0.0 } else { mix.gain[input_index] });
            // The OUTPUT of each bus, ramped across the block.
            for bus_index in 0..BUSES {
                let gain_end = out_gain(out_db[bus_index]);
                for (frame_index, sample) in mixed[bus_index].iter_mut().enumerate() {
                    *sample *= go[bus_index] + (gain_end - go[bus_index]) * (frame_index + 1) as f64 / frame_count as f64;
                }
                go[bus_index] = gain_end;
                peaks(&[mixed[bus_index].iter().map(|sample| *sample as f32).collect()], &mut out_peak[bus_index]);
            }
        }
        for (flow, block) in outputs.iter().zip(&mixed) {
            wbs_mxl::write_planar(flow, std::slice::from_ref(block));
        }
        for (input_index, flow) in pilots.iter().enumerate() {
            let block = pilot_block(pilot_gains[input_index], pilot_targets[input_index], pilot_frame, frame_count);
            pilot_gains[input_index] = pilot_targets[input_index];
            wbs_mxl::write_planar(flow, std::slice::from_ref(&block));
        }
        pilot_frame += frame_count as u64;
        // On the wall clock (no input runs) a pass each 5 milliseconds is enough.
        // Sound in or out keeps the short pace; at rest one pass each 20 milliseconds.
        let wait = pace.after(heard_in || mixed.iter().any(|block| loud_slice(block)), Instant::now());
        std::thread::sleep(if wait == MIXER_REST || lead.at().is_some() { wait } else { Duration::from_millis(5) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first input is fed by the output of the mixer itself: the output runs on, in real time, with and
    /// without another input (Ward-Beck-Audio-Tap#52).
    #[test]
    fn an_input_fed_by_its_own_output_does_not_stop_the_mixer() {
        let folder = std::env::temp_dir().join(format!("wbs-a566-loop-{}", std::process::id()));
        let flow = |id: &str| {
            let flow = Arc::new(MxlFlow::new(&folder.to_string_lossy(), "dom", id, id, 48000, 1, 480_000, 256, "rack"));
            flow.set_clock_locked(false);
            flow.birth();
            flow
        };
        let (out, source_flow) = (flow("out"), flow("src"));
        let mut readers: Vec<InputReader> = [&out, &source_flow].iter().map(|flow| InputReader { source: flow.flow_id.clone(), reader: Some(Reader::Own((*flow).clone())), cursor: 0 }).collect();
        let start = Instant::now();
        let mut lead = Lead::new(48000, start);
        let mut all = 0;
        // 5 s in steps of 5 milliseconds; the other input comes after the first second.
        for step in 1..=1000u64 {
            if step > 200 {
                wbs_mxl::write_planar(&source_flow, &[vec![0.5; 240]]);
            }
            let frame_count = frames(&mut readers, &mut lead, start + Duration::from_millis(5 * step));
            for reader in readers.iter_mut() {
                let available = reader.available().min(frame_count);
                reader.cursor = (reader.cursor + available) % 480_000;
            }
            if frame_count > 0 {
                wbs_mxl::write_planar(&out, &[vec![0.0; frame_count]]);
            }
            all += frame_count;
        }
        let _ = std::fs::remove_dir_all(&folder);
        assert!(all.abs_diff(5 * 48000) < 12_000, "{all} frames in 5 s");
    }
}
