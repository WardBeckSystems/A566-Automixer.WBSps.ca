// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The worker thread of the rack: it reads a block from each input, mixes it and writes the four bus flows.
//!
//! Why a separate file: the thread is one job, apart from the API (Application Programming Interface, lib.rs) and the mixer (automix.rs). lib.rs starts
//! `worker` from `start`. The opener thread (wbs_rackio opener.rs) opens and closes the inputs, and each buffer stays from
//! pass to pass, so that a pass opens no file and allocates nothing (WardBeckSystems/WBSps.ca-Site-building-tools#64).

use crate::automix::decibels_to_gain;
use crate::{bus_flow, bus_label, out_gain, pilot_block, pilot_flow, rack, Input, Rack, Setup, BUSES, DUCKER, INPUTS, NAMES, RATE, FLOW_REVISION, SENS_RANGE, WEIGHT_RANGE};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
use wbs_rackio::block_loop::{self, BlockWorker, Seen};
use wbs_rackio::lead::Lead;
use wbs_rackio::opener::{Clerk, Opener, Tried};
use wbs_rackio::pace::{loud, loud64, Pace, MIXER_REST};
use wbs_rackio::{hold_peak, lock, Buffers, HeldReader, MAXIMUM_BLOCK, MAXIMUM_CHANNELS, RING_SECONDS};

/// One input of the worker. The opener has the name of its flow.
#[derive(Default)]
struct InputReader {
    reader: Option<HeldReader>,
    /// The opener thread opens the flow now.
    is_waiting: bool,
}

impl InputReader {
    /// Gives the number of new frames (at most `MAXIMUM_BLOCK`), or None when no flow is open. A flow that opens now counts
    /// as an open one with no frames, so that it stays the clock.
    fn available(&mut self) -> Option<usize> {
        match &mut self.reader {
            Some(reader) => Some(reader.available().unwrap_or(0)),
            None => self.is_waiting.then_some(0),
        }
    }
    /// Reads `frame_count` frames, with silence when the input has fewer, into the buffers of the reader, and gives the
    /// first channel: `silence` while the flow opens, nothing with no flow.
    ///
    /// Why: the mixer needs one block of the same length from each input. A read of a flow that its writer made again would
    /// make its old files again, so the check comes immediately before the read.
    fn take<'block>(&'block mut self, frame_count: usize, silence: &'block [Vec<f32>]) -> &'block [Vec<f32>] {
        match &mut self.reader {
            Some(reader) if !reader.is_let_go() => {
                let available = reader.available().unwrap_or(0).min(frame_count);
                let block = reader.read(available, frame_count);
                &block[..block.len().min(1)]
            }
            None if self.is_waiting => silence,
            _ => &[],
        }
    }
}

/// The clerk of the opener thread: it notes the names of the inputs and what is wrong with those that were not open.
pub(crate) struct AutomixClerk;

impl Clerk for AutomixClerk {
    fn settle(&mut self, tried: &mut [Tried]) {
        // A flow that was not looked for now keeps what was wrong with it.
        for entry in tried.iter_mut().filter(|entry| entry.is_new) {
            entry.problem = settle_input(entry).unwrap_or_default();
        }
        let problems: Vec<&str> = tried.iter().map(|entry| entry.problem.as_str()).filter(|problem| !problem.is_empty()).collect();
        let mut rack_state = lock(rack());
        let any_flow = rack_state.inputs.iter().any(|input| !input.flow.is_empty());
        if !tried.is_empty() {
            rack_state.error = problems.join("; ");
        } else if !any_flow || !rack_state.error.contains("Hz") {
            rack_state.error.clear();
        }
    }
}

/// Notes the name of an input that was opened, and refuses one that is too wide. Gives what is wrong with it. A rate that is
/// not the rack's is a problem, but the input is read all the same.
fn settle_input(entry: &mut Tried) -> Option<String> {
    let name = NAMES[entry.place];
    let Some(opened) = &entry.reader else { return Some(format!("{name}: {} not found", entry.source)) };
    let (channels, rate) = (opened.channels(), opened.rate());
    if !(1..=MAXIMUM_CHANNELS).contains(&channels) {
        entry.reader = None;
        return Some(format!("{name}: {channels} channels (1 … {MAXIMUM_CHANNELS})"));
    }
    let label = opened.label();
    let input = &mut lock(rack()).inputs[entry.place];
    if input.flow == entry.source {
        input.label = label;
    }
    (rate != RATE).then(|| format!("{name}: {rate} Hz (the bucket runs at 48 kHz)"))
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
    let available: [Option<usize>; INPUTS] = std::array::from_fn(|input_index| readers.get_mut(input_index).and_then(InputReader::available));
    let was = lead.at();
    let frame_count = lead.frames(&available, MAXIMUM_BLOCK, now);
    if let Some(clock_index) = lead.at().filter(|_| lead.at() != was) {
        // What waited in the input while it was not the clock is old audio.
        if let Some(reader) = &mut readers[clock_index].reader {
            reader.keep(frame_count);
        }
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
    /// The thread that opens and closes the inputs, one place for each.
    opener: Opener,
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
    /// The block of each input after its SENSITIVITY (empty: no audio).
    trimmed: Vec<Vec<f64>>,
    mixed: Buffers<f64>,
    pilot: Buffers<f64>,
    /// One silent channel of the block.
    silence: Buffers<f32>,
}

impl Worker {
    /// Makes the worker with no input open yet, the four bus flows and the eight pilot flows.
    fn new(now: fn() -> Instant, opener: Opener) -> Worker {
        {
            // Room for each meter, so that the audio thread allocates nothing.
            let mut rack_state = lock(rack());
            let Rack { inputs, out_peak, .. } = &mut *rack_state;
            inputs.iter_mut().map(|input| &mut input.peak).chain(out_peak).for_each(|peak| peak.reserve(1));
        }
        Worker {
            now,
            seen_revision: Seen::new(),
            readers: (0..INPUTS).map(|_| InputReader::default()).collect(),
            opener,
            lead: Lead::new(RATE, now()),
            pace: Pace::new(now(), Duration::from_millis(2), MIXER_REST),
            output_gains: [1.0; BUSES],
            outputs: ensure_outputs(),
            pilots: make_pilots(),
            pilot_gains: [0.0; INPUTS],
            pilot_frame: 0,
            trimmed: (0..INPUTS).map(|_| Vec::with_capacity(MAXIMUM_BLOCK)).collect(),
            mixed: Buffers::new(BUSES),
            pilot: Buffers::new(1),
            silence: Buffers::new(1),
        }
    }

    /// After a change by the user (a new revision): asks for the flows that the inputs have now.
    fn follow_settings(&mut self) {
        if !self.seen_revision.changed(&FLOW_REVISION) {
            return;
        }
        let now = (self.now)();
        self.pace.wake(now); // a change by the user runs at the short pace at once
        for (input_index, (input, setting)) in self.readers.iter_mut().zip(&lock(rack()).inputs).enumerate() {
            if self.opener.source(input_index) != setting.flow {
                if let Some(reader) = input.reader.take() {
                    self.opener.give_back(reader);
                }
                self.opener.want(input_index, &setting.flow, now);
            }
        }
        self.opener.ask(); // the error text follows the settings
    }

    /// Gives the readers of the flows that were made again back, and asks for the new ones.
    fn release_replaced(&mut self) {
        let now = (self.now)();
        for (input_index, input) in self.readers.iter_mut().enumerate() {
            if let Some(reader) = input.reader.take_if(|reader| reader.is_let_go()) {
                self.opener.again(input_index, reader, now);
            }
        }
    }

    /// Takes the inputs that were opened since the last pass, each from its head.
    fn take_opened(&mut self) {
        let Worker { opener, readers, now, .. } = self;
        opener.meet(|input_index, reader| readers[input_index].reader.replace(reader));
        let now = now();
        for (input_index, input) in readers.iter_mut().enumerate() {
            input.is_waiting = input.reader.is_none() && opener.is_waiting(input_index, now);
        }
    }

    /// Reads one block of each input, mixes them onto the four buses in `mixed`, and sets the meters, all under one lock.
    /// Gives the pilot gain that each input goes to, and whether an input carries sound.
    fn mix(&mut self, frame_count: usize) -> ([f64; INPUTS], bool) {
        let silence = self.silence.silent(1, frame_count);
        let mut heard = false;
        let mut rack_state = lock(rack());
        let Rack { inputs, mix, hold, output_decibels, out_peak, gated, gate_off_decibels, .. } = &mut *rack_state;
        for ((reader, input), trimmed) in self.readers.iter_mut().zip(inputs.iter_mut()).zip(&mut self.trimmed) {
            let block = reader.take(frame_count, silence);
            heard |= loud(block);
            // SENSITIVITY, ramped across the block. The meter of each input reads after it.
            trim(block.first().map_or(&[], Vec::as_slice), input, trimmed);
        }
        let trimmed = &self.trimmed;
        let setup = setup_of(inputs, *gated, *gate_off_decibels);
        let mixed = self.mixed.silent(BUSES, frame_count);
        mix.mix(trimmed, &setup, *hold, mixed);
        // an input that is off or has no audio has a silent pilot, whatever gain it held
        let pilot_targets = std::array::from_fn(|input_index| if inputs[input_index].mute || trimmed[input_index].is_empty() { 0.0 } else { mix.gain[input_index] });
        set_output_levels(mixed, &mut self.output_gains, output_decibels, out_peak);
        (pilot_targets, heard)
    }

    /// Writes the pilot tone of each input, its gain ramped to the target.
    fn write_pilots(&mut self, pilot_targets: [f64; INPUTS], frame_count: usize) {
        for (input_index, flow) in self.pilots.iter().enumerate() {
            let block = self.pilot.silent(1, frame_count);
            pilot_block(self.pilot_gains[input_index], pilot_targets[input_index], self.pilot_frame, &mut block[0]);
            self.pilot_gains[input_index] = pilot_targets[input_index];
            wbs_mxl::write_planar(flow, block);
        }
        self.pilot_frame += frame_count as u64;
    }
}

impl BlockWorker for Worker {
    /// Follows the settings, gives the flows that were made again back, and takes what was opened.
    fn rewire(&mut self) {
        self.follow_settings();
        self.release_replaced();
        self.take_opened();
    }

    /// Mixes the block that is due and writes the buses and the pilots. Gives the time to wait before the next pass.
    fn mix_block(&mut self) -> Duration {
        let frame_count = frames(&mut self.readers, &mut self.lead, (self.now)());
        if frame_count == 0 {
            return block_loop::wait_without_a_block(&self.pace);
        }
        let (pilot_targets, heard_in) = self.mix(frame_count);
        let mixed = self.mixed.first(BUSES);
        for (flow, block) in self.outputs.iter().zip(mixed) {
            wbs_mxl::write_planar(flow, std::slice::from_ref(block));
        }
        let heard = heard_in || loud64(mixed);
        self.write_pilots(pilot_targets, frame_count);
        // On the wall clock (no input runs) a pass each 5 milliseconds is enough.
        // Sound in or out keeps the short pace; at rest one pass each 20 milliseconds.
        let wait = self.pace.after(heard, (self.now)());
        if wait == MIXER_REST || self.lead.at().is_some() { wait } else { Duration::from_millis(5) }
    }
}

/// Writes the block of one input after its SENSITIVITY into `trimmed`, ramped from the gain of the last block, and sets its
/// meter. An empty block (no audio) gives an empty one.
fn trim(block: &[f32], input: &mut Input, trimmed: &mut Vec<f64>) {
    trimmed.clear();
    if block.is_empty() {
        input.peak.clear();
        return;
    }
    let (gain_start, gain_end) = (input.sensitivity_gain, decibels_to_gain(input.sensitivity_decibels.clamp(SENS_RANGE[0], SENS_RANGE[1])));
    input.sensitivity_gain = gain_end;
    trimmed.extend(block.iter().enumerate().map(|(frame_index, sample)| f64::from(*sample) * (gain_start + (gain_end - gain_start) * (frame_index + 1) as f64 / block.len() as f64)));
    set_meter(trimmed, &mut input.peak);
}

/// Sets the meter of one channel.
fn set_meter(channel: &[f64], peak: &mut Vec<f32>) {
    peak.resize(1, 0.0);
    hold_peak(&mut peak[0], channel.iter().map(|sample| *sample as f32), channel.len(), RATE);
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
        set_meter(bus, &mut out_peak[bus_index]);
    }
}

/// Runs the rack on this thread: each pass reads a block from each input, mixes it and writes the four
/// buses. It never returns.
///
/// Why: the mix must run all the time, also while no face shows it. An input that gives frames in real
/// time is the clock; without one, the wall clock is the clock (`frames`). The two steps are those of wbs_rackio
/// `BlockWorker`; the loop is not `block_loop::run`, which would give this thread real-time priority, and this rack
/// runs at ordinary priority.
pub(crate) fn worker() {
    let mut worker = Worker::new(Instant::now, Opener::start("a566-open", INPUTS, AutomixClerk));
    loop {
        let wait = worker.pass();
        std::thread::sleep(wait);
    }
}

/// The recorded blocks of a run.
#[cfg(test)]
#[path = "recording_tests.rs"]
mod recording_tests;

/// The proof that a warm pass allocates nothing and opens no file.
#[cfg(test)]
#[path = "allocation_tests.rs"]
mod allocation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, MutexGuard};
    use wbs_rackio::Reader;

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
        let mut readers: Vec<InputReader> = [&out, &source_flow].iter().map(|flow| InputReader { reader: HeldReader::new(Reader::Own((*flow).clone())), is_waiting: false }).collect();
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
                reader.take(frame_count, &[]);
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
        // The rings of a test are in a folder of its own (wbs_log::test_folder), not in one that two programs share.
        std::env::remove_var("WBS_SHM_BASE");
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
        let mut worker = Worker::new(Instant::now, Opener::new(INPUTS));
        for flow in &worker.outputs {
            flow.birth();
            flow.set_clock_locked(false);
        }
        // A clock from the future gives no frames: the first passes only ask for the input and take it.
        worker.lead = Lead::new(RATE, Instant::now() + Duration::from_secs(60));
        worker.pass();
        worker.opener.desk().look(Instant::now(), &mut AutomixClerk);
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
