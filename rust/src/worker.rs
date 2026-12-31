// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The worker thread of the rack: it reads a block from each input, mixes it and writes the four bus flows.
//!
//! Why a separate file: the thread is one job, apart from the API (Application Programming Interface, lib.rs) and the mixer (automix.rs). lib.rs starts
//! `worker` from `start`.

use crate::automix::decibels_to_gain;
use crate::{bus_flow, bus_label, out_gain, pilot_block, pilot_flow, rack, Input, Rack, Setup, BUSES, DUCKER, INPUTS, NAMES, RATE, FLOW_REVISION, SENS_RANGE, WEIGHT_RANGE};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
use wbs_rackio::block_loop::{self, BlockWorker, Every, Seen};
use wbs_rackio::lead::Lead;
use wbs_rackio::pace::{loud_slice, Pace, MIXER_REST};
use wbs_rackio::{lock, peaks, Reader, MAXIMUM_BLOCK, MAXIMUM_CHANNELS, RING_SECONDS};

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
    /// Gives the number of new frames (maximum MAXIMUM_BLOCK). When the reader is too far behind, it jumps ahead.
    ///
    /// Why: the worker reads only what came since the last block. A closed flow lets the reader go.
    fn available(&mut self) -> usize {
        let Some(reader) = &self.reader else { return 0 };
        let Some(head) = reader.head() else {
            self.reader = None;
            return 0;
        };
        let ring_length = reader.ring_length().max(1);
        let mut available = (head + ring_length - self.cursor) % ring_length;
        if available > MAXIMUM_BLOCK {
            self.cursor = (head + ring_length - MAXIMUM_BLOCK) % ring_length;
            available = MAXIMUM_BLOCK;
        }
        available
    }
    /// Lets all but the newest `n` frames go. Why: what waited in an input while it was not the clock is old audio.
    fn keep(&mut self, newest: usize) {
        if let Some((head, ring_length)) = self.reader.as_ref().and_then(|reader| reader.head().map(|head| (head, reader.ring_length().max(1)))) {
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
        let ring_length = reader.ring_length().max(1);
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
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), &id, &label, RATE, 1, RATE as usize * RING_SECONDS, 256, "rack"));
            wbs_mxl::register_flow(flow.clone());
            wbs_log::information("a566", &format!("writing {id} ({label})"));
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
            let flow = Arc::new(MxlFlow::new(&mxl_engine.shared_memory_base_folder(), &mxl_engine.domain_id(), &id, &label, RATE, 1, RATE as usize * RING_SECONDS, 256, "rack"));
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
    let frame_count = lead.frames(&avail, MAXIMUM_BLOCK, now);
    if let Some(clock_index) = lead.at().filter(|_| lead.at() != was) {
        readers[clock_index].keep(frame_count);
    }
    frame_count
}

/// What the worker thread keeps from one pass to the next.
///
/// Why: `pass` (wbs_rackio `BlockWorker`) does one block and comes back, so a test can drive the mix one pass at a time.
struct Worker {
    /// The time now. A test gives its own.
    now: fn() -> Instant,
    seen_revision: Seen,
    readers: Vec<InputReader>,
    /// Opens the inputs that are not open, at most once a second.
    tries: Every,
    lead: Lead,
    /// The pace: 2 milliseconds (5 milliseconds on the wall clock) while sound comes in or goes out, 20 milliseconds once all was silent for 4 s
    /// (Ward-Beck-Audio-Tap#38). Why: with nothing routed the automixer mixed silence 200 times a second.
    pace: Pace,
    /// The OUTPUT gain of each bus at the end of the last block.
    output_gains: [f64; BUSES],
    outputs: Vec<Arc<MxlFlow>>,
    pilots: Vec<Arc<MxlFlow>>,
    pilot_gains: [f64; INPUTS],
    pilot_frame: u64,
}

impl Worker {
    /// Makes the worker with no input open yet, the four bus flows and the eight pilot flows.
    fn new(now: fn() -> Instant) -> Worker {
        Worker {
            now,
            seen_revision: Seen::new(),
            readers: (0..INPUTS).map(|_| InputReader::new("")).collect(),
            tries: Every::new(Duration::from_secs(1)),
            lead: Lead::new(RATE, now()),
            pace: Pace::new(now(), Duration::from_millis(2), MIXER_REST),
            output_gains: [1.0; BUSES],
            outputs: ensure_outputs(),
            pilots: make_pilots(),
            pilot_gains: [0.0; INPUTS],
            pilot_frame: 0,
        }
    }

    /// After a change by the user (a new revision): takes the flows that the inputs have now.
    fn follow_settings(&mut self) {
        if !self.seen_revision.changed(&FLOW_REVISION) {
            return;
        }
        self.pace.wake((self.now)()); // a change by the user runs at the short pace at once
        let want: Vec<String> = lock(rack()).inputs.iter().map(|input| input.flow.clone()).collect();
        for (reader, wanted) in self.readers.iter_mut().zip(&want) {
            if reader.source != *wanted {
                *reader = InputReader::new(wanted);
            }
        }
        self.tries.now();
        if want.iter().all(String::is_empty) {
            lock(rack()).error.clear();
        }
    }

    /// Lets the readers of the flows that the engine made again go.
    fn release_replaced(&mut self) {
        for reader in self.readers.iter_mut() {
            if reader.replaced() {
                *reader = InputReader::new(&reader.source.clone());
                self.tries.now();
            }
        }
    }

    /// Opens the inputs that are not open, at most once a second. With none missing, clears an error that is not about
    /// a rate.
    fn open_missing(&mut self) {
        if !self.readers.iter().any(|reader| !reader.source.is_empty() && reader.reader.is_none()) {
            let mut rack_state = lock(rack());
            if !rack_state.error.is_empty() && !rack_state.error.contains("Hz") {
                rack_state.error.clear();
            }
            return;
        }
        if !self.tries.due((self.now)()) {
            return;
        }
        let mut problems: Vec<String> = Vec::new();
        for (input_index, reader) in self.readers.iter_mut().enumerate() {
            if reader.source.is_empty() || reader.reader.is_some() {
                continue;
            }
            open_input(input_index, reader, &mut problems);
        }
        lock(rack()).error = problems.join("; ");
    }

    /// Mixes one block of each input onto the four buses, `mixed` (silent on entry), and sets the meters, all under one
    /// lock. Gives the pilot gain that each input goes to.
    fn mix(&mut self, raw: Vec<Vec<f64>>, mixed: &mut [Vec<f64>], frame_count: usize) -> [f64; INPUTS] {
        let mut rack_state = lock(rack());
        let Rack { inputs, mix, hold, output_decibels, out_peak, gated, gate_off_decibels, .. } = &mut *rack_state;
        // SENSITIVITY, ramped across the block. The meter of each input reads after it.
        let trimmed: Vec<Vec<f64>> = raw.into_iter().zip(inputs.iter_mut()).map(|(block, input)| trim(block, input, frame_count)).collect();
        let setup = setup_of(inputs, *gated, *gate_off_decibels);
        mix.mix(&trimmed, &setup, *hold, mixed);
        // an input that is off or has no audio has a silent pilot, whatever gain it held
        let pilot_targets = std::array::from_fn(|input_index| if inputs[input_index].mute || trimmed[input_index].is_empty() { 0.0 } else { mix.gain[input_index] });
        set_output_levels(mixed, &mut self.output_gains, output_decibels, out_peak);
        pilot_targets
    }

    /// Writes the pilot tone of each input, its gain ramped to the target.
    fn write_pilots(&mut self, pilot_targets: [f64; INPUTS], frame_count: usize) {
        for (input_index, flow) in self.pilots.iter().enumerate() {
            let block = pilot_block(self.pilot_gains[input_index], pilot_targets[input_index], self.pilot_frame, frame_count);
            self.pilot_gains[input_index] = pilot_targets[input_index];
            wbs_mxl::write_planar(flow, std::slice::from_ref(&block));
        }
        self.pilot_frame += frame_count as u64;
    }
}

impl BlockWorker for Worker {
    /// Follows the settings, lets the flows that were made again go, and opens what is missing.
    fn rewire(&mut self) {
        self.follow_settings();
        self.release_replaced();
        self.open_missing();
    }

    /// Mixes the block that is due and writes the buses and the pilots. Gives the time to wait before the next pass.
    fn mix_block(&mut self) -> Duration {
        let frame_count = frames(&mut self.readers, &mut self.lead, (self.now)());
        if frame_count == 0 {
            return block_loop::wait_without_a_block(&self.pace);
        }
        let raw: Vec<Vec<f64>> = self.readers.iter_mut().map(|reader| if reader.reader.is_some() { reader.take(frame_count) } else { Vec::new() }).collect();
        let heard_in = raw.iter().any(|block| loud_slice(block));
        let mut mixed = vec![vec![0.0; frame_count]; BUSES];
        let pilot_targets = self.mix(raw, &mut mixed, frame_count);
        for (flow, block) in self.outputs.iter().zip(&mixed) {
            wbs_mxl::write_planar(flow, std::slice::from_ref(block));
        }
        self.write_pilots(pilot_targets, frame_count);
        // On the wall clock (no input runs) a pass each 5 milliseconds is enough.
        // Sound in or out keeps the short pace; at rest one pass each 20 milliseconds.
        let wait = self.pace.after(heard_in || mixed.iter().any(|block| loud_slice(block)), (self.now)());
        if wait == MIXER_REST || self.lead.at().is_some() { wait } else { Duration::from_millis(5) }
    }
}

/// Opens input `input_index` at its head and takes its label, or says in `problems` why not. A rate that is not the
/// rack's is a problem, but the input is read all the same.
fn open_input(input_index: usize, reader: &mut InputReader, problems: &mut Vec<String>) {
    match Reader::open(&reader.source) {
        Some(opened) if (1..=MAXIMUM_CHANNELS).contains(&opened.channels()) => {
            if opened.rate() != RATE {
                problems.push(format!("{}: {} Hz (the bucket runs at 48 kHz)", NAMES[input_index], opened.rate()));
            }
            reader.cursor = opened.head().unwrap_or(0);
            lock(rack()).inputs[input_index].label = opened.label();
            reader.reader = Some(opened);
        }
        Some(opened) => problems.push(format!("{}: {} channels (1 … {MAXIMUM_CHANNELS})", NAMES[input_index], opened.channels())),
        None => problems.push(format!("{}: {} not found", NAMES[input_index], reader.source)),
    }
}

/// Gives the block of one input after its SENSITIVITY, ramped from the gain of the last block, and sets its meter.
fn trim(block: Vec<f64>, input: &mut Input, frame_count: usize) -> Vec<f64> {
    if block.is_empty() {
        input.peak.clear();
        return block;
    }
    let (gain_start, gain_end) = (input.sensitivity_gain, decibels_to_gain(input.sensitivity_decibels.clamp(SENS_RANGE[0], SENS_RANGE[1])));
    input.sensitivity_gain = gain_end;
    let trimmed_block: Vec<f64> = block.iter().enumerate().map(|(frame_index, sample)| sample * (gain_start + (gain_end - gain_start) * (frame_index + 1) as f64 / frame_count as f64)).collect();
    peaks(&[trimmed_block.iter().map(|sample| *sample as f32).collect()], &mut input.peak);
    trimmed_block
}

/// Gives the settings of the inputs as the mixer takes them. Why: then the mixer needs no state of the rack.
fn setup_of(inputs: &[Input], gated: [bool; DUCKER], gate_off_decibels: f64) -> Setup {
    Setup {
        weight: std::array::from_fn(|input_index| decibels_to_gain(inputs[input_index].weight_decibels.clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]))),
        focus: std::array::from_fn(|input_index| inputs[input_index].focus),
        mode: std::array::from_fn(|input_index| inputs[input_index].mode()),
        group: std::array::from_fn(|input_index| inputs[input_index].group.min(DUCKER)),
        duck_decibels: std::array::from_fn(|input_index| inputs[input_index].duck_decibels),
        assign: std::array::from_fn(|input_index| inputs[input_index].buses),
        gated,
        gate_off_decibels,
    }
}

/// Puts the OUTPUT of each bus on it, ramped across the block from `gains`, and sets the meter of the bus.
fn set_output_levels(mixed: &mut [Vec<f64>], gains: &mut [f64; BUSES], output_decibels: &[f64; BUSES], out_peak: &mut [Vec<f32>]) {
    for (bus_index, bus) in mixed.iter_mut().enumerate().take(BUSES) {
        let gain_end = out_gain(output_decibels[bus_index]);
        let frame_count = bus.len();
        for (frame_index, sample) in bus.iter_mut().enumerate() {
            *sample *= gains[bus_index] + (gain_end - gains[bus_index]) * (frame_index + 1) as f64 / frame_count as f64;
        }
        gains[bus_index] = gain_end;
        peaks(&[bus.iter().map(|sample| *sample as f32).collect()], &mut out_peak[bus_index]);
    }
}

/// Runs the rack on this thread: each pass opens the inputs, reads a block from each, mixes it and writes the four
/// buses. It never returns.
///
/// Why: the mix must run all the time, also while no face shows it. An input that gives frames in real
/// time is the clock; without one, the wall clock is the clock (`frames`). The two steps are those of wbs_rackio
/// `BlockWorker`; the loop is not `block_loop::run`, which would give this thread real-time priority, and this rack
/// runs at ordinary priority.
pub(crate) fn worker() {
    let mut worker = Worker::new(Instant::now);
    loop {
        let wait = worker.pass();
        std::thread::sleep(wait);
    }
}

/// The recorded blocks of a run.
#[cfg(test)]
#[path = "recording_tests.rs"]
mod recording_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, MutexGuard};

    /// Keeps the one rack and its output flows for one test at a time.
    pub(super) fn rack_in_use() -> MutexGuard<'static, ()> {
        static IN_USE: Mutex<()> = Mutex::new(());
        lock(&IN_USE)
    }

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

    /// An input that is out of the automix goes straight onto BUS 1: once its gain ramp is done, each sample that
    /// comes in is the sample that a pass writes.
    #[test]
    fn a_pass_writes_every_sample_of_a_manual_input_onto_its_bus() {
        const FRAMES: usize = 4800;
        let _alone = rack_in_use();
        *lock(rack()) = Rack::new();
        let media = engine();
        let id = "wbs-a566-test-input";
        let source = Arc::new(MxlFlow::new(&media.shared_memory_base_folder(), &media.domain_id(), id, id, RATE, 1, 480_000, 256, "rack"));
        source.birth();
        source.set_clock_locked(false);
        wbs_mxl::register_flow(source.clone());
        {
            let mut rack_state = lock(rack());
            rack_state.inputs[0].flow = id.into();
            rack_state.inputs[0].auto = false;
        }
        FLOW_REVISION.fetch_add(1, Ordering::AcqRel);
        let mut worker = Worker::new(Instant::now);
        for flow in &worker.outputs {
            flow.birth();
            flow.set_clock_locked(false);
        }
        // A clock from the future gives no frames: the first pass only opens the input.
        worker.lead = Lead::new(RATE, Instant::now() + Duration::from_secs(60));
        worker.pass();
        let samples: Vec<f64> = (0..FRAMES).map(|frame| 0.5 * (frame + 1) as f64 / FRAMES as f64).collect();
        source.write_planar(std::slice::from_ref(&samples));
        worker.lead = Lead::new(RATE, Instant::now() - Duration::from_millis(200));
        worker.pass();
        // The second block: the gain is at unity now.
        source.write_planar(std::slice::from_ref(&samples));
        worker.pass();

        let bus = &worker.outputs[0];
        let written = bus.read_planar((bus.write_head() + bus.buffer_length - FRAMES) % bus.buffer_length, FRAMES);
        for (frame, sample) in samples.iter().enumerate() {
            assert!((written[0][frame] - *sample as f32).abs() < 1e-6, "frame {frame}: {} not {sample}", written[0][frame]);
        }
        let mut rack_state = lock(rack());
        rack_state.inputs[0] = crate::Input::new();
    }
}
