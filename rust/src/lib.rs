// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The A566 rack (MIX): an automatic microphone mixer.
//!
//! Why: the user asked for it (user, 2026-12-07: "an automatic multi-mic audio input for mixing automatically",
//! modules "HOST, SIDEKICK, then GUEST 1 2 3 4, then REMOTE 1 and REMOTE 2").
//!
//! This file holds the state of the rack, its API (Application Programming Interface) and its start. Other files:
//! - automix.rs: the mixer (gain sharing, DIALOG, FOCUS, the ducker).
//! - worker.rs: the thread that reads the inputs and writes the buses.
//! - store.rs: the settings in a566.json.
//! - plugin.rs: the plugin that connects the crate to the Tap host.
//!
//! Eight inputs. Each input is the first channel of an MXL (Media eXchange Layer) flow, after its SENSITIVITY trim (−20 … +20 decibels). Each
//! module has these controls (user, 2026-12-07: "a detector for dialog, and one for weight and one for focus and one
//! for reduction and a button for mute and a button for remove from automix"):
//! - DIALOG: a lamp. It comes on when a person talks into the input: the voice band (200 hertz … 4 kHz) is 9 decibels above
//!   the noise floor of the input. The floor follows the lowest level, and goes up by 10 decibels per second. Thus the
//!   detector learns a steady hum or fan in a few seconds, and the lamp goes off. The lamp stays on for 250 milliseconds.
//! - WEIGHT: −20 … +10 decibels. How much this input pulls the mix to itself.
//! - FOCUS: 0 … 100 %. What the automixer hears on this input: the whole band (0) or only the voice band (100 %).
//!   Thus music, rumble and hiss in a microphone get less of the mix.
//! - REDUCTION: how much the automixer has the input down now, in decibels.
//! - MUTE: the input is off the mix.
//! - AUTO: lit = in the automix. Out = removed from the automix: straight through at unity.
//! - GROUP: A, B or C are three automixers. Each shares its own budget of one microphone among its inputs. X is a
//!   DUCKER (a music or ambience bed). It goes down by DUCK decibels (−40 … 0, its own knob in the place of WEIGHT) while
//!   a person in A, B or C talks (DIALOG). It stays down for 2 s after, goes down in 50 milliseconds, and comes up in 1 s.
//! - BUS 1 … 4: the mix assigns, the buses that the input is on (user, 2026-12-07: "need to be on mix assign busses
//!   and groups").
//!
//! Gain sharing uses the Dugan topology (user, 2026-12-07, the "Speech System Automatic Mixer" block diagram):
//! - The program path is clean: input → VCA (Voltage Controlled Amplifier) → mix bus. No filter is in it.
//! - A side chain taps each input after its SENSITIVITY, × its WEIGHT (an amplitude), through its frequency
//!   weighting (FOCUS), into a level detector (rectified, 5 milliseconds attack, 100 milliseconds release). This gives Lᵢ.
//! - The master section adds them, and the VCA of each input gets:
//!
//! ```text
//! gᵢ = wᵢ·Lᵢ / (ε + Σₖ wₖ·Lₖ)        over the AUTO inputs of its group
//! ```
//!
//! The gains always add up to one, the same as one open microphone. One talker gets 0 decibels and the others go down. Two
//! equal talkers get −6 decibels each (their sum is unity). With no talker, each input gets 1/N, at the level of the room.
//! Thus the noise floor does not increase when you add microphones. In digital silence (below −80 dBFS), the gains
//! stay where the last talker left them (LAST MICROPHONE HOLD, on by default). With HOLD off, they share out evenly. Each
//! gain moves on a 2 milliseconds ramp (no zipper noise).
//!
//! GATED (per group A … C, XTM.WBSps.ca#132): in place of the shares, a gate on each AUTO input (threshold 9 decibels over
//! its noise floor, hold 0.5 s, the M467 curve), OFF ATTENUATION for a closed microphone, every gain × 1/√NOM, and LAST MICROPHONE
//! ON with LAST MICROPHONE HOLD (automix.rs).
//!
//! NOM (Number of Open Microphones) is the number of open microphones that the mix is equal to: 1 / Σ share² (1: one voice has all of it; N: all
//! are equal).
//!
//! Four transmitters, wbs-a566-bus1 … 4 ("D4N BUS n", 1 channel each): the sum of the inputs on the bus, each at
//! its gain, × the OUTPUT of the bus (−80 = OFF … +10 decibels).
//!
//! Eight pilot tones, wbs-a566-pilot1 … 8 ("D4N HOST PILOT" …, 1 channel each): a 1 kHz sine whose level is the input's
//! automix gain (gain 1 = −18 dBFS, 0 on a VU (Volume Unit) meter; off or no input = silence). Why: user, 2026-12-24:
//! "each gain reduction meter should export a pilot tone that can drive other meters showing the priority".
//!
//! API:
//! - GET  /api/a566: `{channels: [{ch, name, flow, label, sens_db, weight_db, focus, mute, auto, group: "A"…"X",`
//!   `duck_db, buses: [bool ×4], dialog, dbfs, gain_db}] ×8, hold, nom: {A, B, C}, gated: {A, B, C}, gate_off_db,`
//!   `buses: [{flow, out_db, dbfs}] ×4, error}`
//! - POST /api/a566: `{ch: 1…8, flow?, sens_db?, weight_db?, focus?, mute?, auto?, group?, duck_db?, buses?: [bool ×4]`
//!   `| {"n": bool}}`, or `{bus: 1…4, out_db}`, or `{hold}`, or `{gated: {"A": bool, …}}`, or `{gate_off_db}`
//!
//! The Tap keeps the settings in a566.json beside the log. types.rs and body.rs are the typed reply and POST body:
//! their JSON (JavaScript Object Notation) Schemas in schema/ give the XTM (Ward-Beck XTM console) face its types (XTM.WBSps.ca#22).
//!
//! # Build with it
//!
//! The mixer runs alone, with no Tap: give it one block of each input, and it fills the four buses.
//!
//! ```
//! use wbs_a566::{AutoMix, Setup, BUSES, INPUTS};
//!
//! let mut mixer = AutoMix::new(48_000);
//! let setup = Setup::default(); // each input: AUTO, group A, on BUS 1
//! let mut microphones: [_; INPUTS] = Default::default(); // an empty input has no audio
//! microphones[0] = (0..4800).map(|t| 0.1 * (t as f64 * 0.13).sin()).collect(); // HOST talks, 1 kHz
//! microphones[1] = vec![0.0; 4800]; // SIDEKICK is open and silent
//! let mut buses = vec![vec![0.0; 4800]; BUSES];
//! mixer.mix(&microphones, &setup, true, &mut buses);
//! assert!(mixer.gain[0] > 0.99 && mixer.gain[1] < 0.01); // HOST has the mix
//! assert!(buses[0].iter().any(|v| v.abs() > 0.09)); // BUS 1 carries it
//! ```

#[cfg(test)]
mod api_tests;
mod automix;
pub mod body;
mod plugin;
mod store;
pub mod types;
mod worker;
pub use automix::{out_gain, AutoMix, Biquad, Mode, Setup, GATE_OFF_DECIBELS, GATE_OFF_RANGE};
pub use plugin::plug;

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use store::{restore, save};
use wbs_mxl::MxlFlow;
use wbs_rackio::lock;
use worker::worker;

/// The names of the eight modules, in rack order. Why: the face, the API, the devices and the parameters show them.
pub const NAMES: [&str; 8] = ["HOST", "SIDEKICK", "GUEST 1", "GUEST 2", "GUEST 3", "GUEST 4", "REMOTE 1", "REMOTE 2"];
/// The number of inputs (8). Why: the mixer, the state and the API count to this number.
pub const INPUTS: usize = NAMES.len();
/// SENSITIVITY, decibels (minimum, maximum). Why: POST, the parameters and the save clamp the trim to it.
pub const SENS_RANGE: [f64; 2] = [-20.0, 20.0];
/// WEIGHT, decibels (minimum, maximum). Why: POST, the parameters and the side chain clamp the weight to it.
pub const WEIGHT_RANGE: [f64; 2] = [-20.0, 10.0];
/// The OUTPUT of a bus, decibels (minimum = OFF, maximum). Why: POST, the parameters and `out_gain` use it.
pub const OUT_RANGE: [f64; 2] = [-80.0, 10.0];
/// The number of mix assign buses (BUS 1 … 4). Why: each bus is one transmitter flow.
pub const BUSES: usize = 4;
/// The groups: A, B and C are automixers, X is the ducker. Why: the API and the parameters give a group by its letter.
pub const GROUPS: [&str; 4] = ["A", "B", "C", "X"];
/// The index of group X (the ducker) in `GROUPS`. Why: the mixer treats each group below this index as an automixer.
pub const DUCKER: usize = 3;
/// DUCK, decibels (minimum, maximum). Why: POST, the parameters and the mixer clamp the dip to it.
pub const DUCK_RANGE: [f64; 2] = [-40.0, 0.0];
/// Gives the MXL flow id of bus `j` (0 … 3): "wbs-a566-bus<j+1>". Why: the worker writes it, and the signal path and
/// the devices find a bus by it.
pub fn bus_flow(bus_index: usize) -> String {
    format!("wbs-a566-bus{}", bus_index + 1)
}
/// Gives the label of bus `j` (0 … 3): "D4N BUS <j+1>". Why: the router and the meters show this label.
fn bus_label(bus_index: usize) -> String {
    format!("D4N BUS {}", bus_index + 1)
}
/// Gives the MXL flow id of the pilot tone of input `input_index` (0 … 7): "wbs-a566-pilot<n>".
pub fn pilot_flow(input_index: usize) -> String {
    format!("wbs-a566-pilot{}", input_index + 1)
}
/// The frequency of a pilot tone, hertz.
const PILOT_HERTZ: f64 = 1000.0;
/// The amplitude of a pilot tone at gain 1: −18 dBFS (decibels relative to full scale).
const PILOT_AMPLITUDE: f64 = 0.125_892_541_179_416_73;
/// Writes a block of a pilot tone into `block`, from frame `start_frame`, its amplitude ramped from the gain `gain_start`
/// to `gain_end` (no zipper noise).
fn pilot_block(gain_start: f64, gain_end: f64, start_frame: u64, block: &mut [f64]) {
    let frame_count = block.len();
    for (frame_index, sample) in block.iter_mut().enumerate() {
        let gain = gain_start + (gain_end - gain_start) * (frame_index + 1) as f64 / frame_count as f64;
        // 48 frames are one period of 1 kHz at 48 kHz: the phase stays exact however long the Tap runs
        let phase = ((start_frame + frame_index as u64) % (RATE as u64 / PILOT_HERTZ as u64)) as f64 * PILOT_HERTZ / RATE as f64;
        *sample = gain * PILOT_AMPLITUDE * (std::f64::consts::TAU * phase).sin();
    }
}
/// The sample rate of the rack, hertz. Why: the mixer and the output flows run at 48 kHz.
const RATE: u32 = 48000;

/// The settings and the meter of one input (one module).
///
/// Why: POST changes it, the save keeps it, and the worker reads it for each block.
#[derive(Clone)]
pub struct Input {
    /// The id of its MXL flow (empty: none).
    pub flow: String,
    /// The last known name of the flow.
    pub label: String,
    /// SENSITIVITY, decibels.
    pub sensitivity_decibels: f64,
    /// WEIGHT, decibels.
    pub weight_decibels: f64,
    /// FOCUS, 0 … 1.
    pub focus: f64,
    /// Off the mix (CHANNEL ON out).
    pub mute: bool,
    /// In the automix (false: removed from it, straight through).
    pub auto: bool,
    /// 0 … 2 = A … C, 3 = X (DUCKER).
    pub group: usize,
    /// The dip of a DUCKER, decibels.
    pub duck_decibels: f64,
    /// On BUS 1 … 4.
    pub buses: [bool; BUSES],
    /// The peak of the input after SENSITIVITY, for the meter.
    peak: Vec<f32>,
    /// The SENSITIVITY gain of the last block (the start of the next ramp).
    sensitivity_gain: f64,
}

impl Input {
    /// Makes an input with the defaults: no flow, 0 decibels, FOCUS 50 %, AUTO, group A, on BUS 1. Why: the rack starts so.
    pub fn new() -> Input {
        Input { flow: String::new(), label: String::new(), sensitivity_decibels: 0.0, weight_decibels: 0.0, focus: 0.5, mute: false, auto: true, group: 0, duck_decibels: -15.0, buses: [true, false, false, false], peak: Vec::new(), sensitivity_gain: 1.0 }
    }
    /// Gives the mode for the mixer: MUTE has priority, then AUTO. Why: the mixer uses only the mode.
    pub fn mode(&self) -> Mode {
        if self.mute { Mode::Off } else if self.auto { Mode::Auto } else { Mode::Man }
    }
}

/// The same as `Input::new`.
impl Default for Input {
    fn default() -> Input {
        Input::new()
    }
}

/// The state of the whole rack. Why: the API, the save and the worker share it under one lock.
struct Rack {
    inputs: Vec<Input>,
    mix: AutoMix,
    hold: bool,
    output_decibels: [f64; BUSES],
    out_peak: Vec<Vec<f32>>,
    outputs: Vec<Arc<MxlFlow>>,
    /// GATED (true) or SHARING, each group A … C.
    gated: [bool; DUCKER],
    /// GATED: OFF ATTENUATION, decibels.
    gate_off_decibels: f64,
    error: String,
}

/// Gives the state of the rack. Why: one state for the API and the worker thread.
fn rack() -> &'static Mutex<Rack> {
    static RACK: OnceLock<Mutex<Rack>> = OnceLock::new();
    RACK.get_or_init(|| Mutex::new(Rack::new()))
}

impl Rack {
    /// Makes the rack as it starts: eight inputs with their defaults, HOLD on, each OUTPUT at 0 decibels.
    ///
    /// Why: `rack()` makes the one rack from it, and the tests make their own.
    fn new() -> Rack {
        Rack { inputs: (0..INPUTS).map(|_| Input::new()).collect(), mix: AutoMix::default(), hold: true, output_decibels: [0.0; BUSES], out_peak: vec![Vec::new(); BUSES], outputs: Vec::new(), gated: [false; DUCKER], gate_off_decibels: GATE_OFF_DECIBELS, error: String::new() }
    }
}

/// The revision of the inputs' flows. Why: POST adds 1 when a flow changes, and the worker then opens the new flows.
static FLOW_REVISION: AtomicU64 = AtomicU64::new(0);

/// Gives a peak in dBFS, to 0.1 decibels (−120 for silence). Why: GET /api/a566 shows the levels in dBFS.
fn peak_decibels(peak: f32) -> f64 {
    if peak > 1e-6 { (20.0 * peak.log10() as f64 * 10.0).round() / 10.0 } else { -120.0 }
}

/// Gives the GET /api/a566 reply: the inputs, HOLD, NOM of each group, the buses and the error.
///
/// Why: the face polls it, and the signal path and the parameters read it.
pub fn status() -> Value {
    // The audio thread waits for this lock: it is held for the copy only, and the text is built after that.
    let reply = reply(&lock(rack()));
    serde_json::to_value(reply).unwrap_or(Value::Null)
}

/// Gives the typed reply of rack `r` (types.rs). Why: `status` sends it, and the tests compare it with the old JSON.
fn reply(rack_state: &Rack) -> types::A566 {
    let groups = [types::Group::A, types::Group::B, types::Group::C, types::Group::X];
    let channels = rack_state
        .inputs
        .iter()
        .enumerate()
        .map(|(input_index, input)| {
            let gain = rack_state.mix.gain[input_index];
            types::AutomixChannel { channel: input_index + 1, name: NAMES[input_index].into(), flow: input.flow.clone(), label: input.label.clone(), sensitivity_decibels: input.sensitivity_decibels, weight_decibels: input.weight_decibels,
                focus: input.focus, mute: input.mute, auto: input.auto, group: groups[input.group.min(DUCKER)], duck_decibels: input.duck_decibels, buses: input.buses, dialog: rack_state.mix.dialog(input_index), dbfs: peak_decibels(input.peak.first().copied().unwrap_or(0.0)),
                gain_decibels: if gain > 1e-6 { (20.0 * gain.log10() * 10.0).round() / 10.0 } else { -120.0 } }
        })
        .collect();
    let group: [usize; INPUTS] = std::array::from_fn(|input_index| rack_state.inputs[input_index].group);
    let nom = (0..DUCKER).map(|group_index| (GROUPS[group_index].to_string(), (rack_state.mix.open_microphones(&group, group_index) * 10.0).round() / 10.0)).collect();
    let buses = (0..BUSES)
        .map(|bus_index| types::Bus { flow: bus_flow(bus_index), output_decibels: rack_state.output_decibels[bus_index], dbfs: peak_decibels(rack_state.out_peak[bus_index].first().copied().unwrap_or(0.0)) })
        .collect();
    let gated = (0..DUCKER).map(|group_index| (GROUPS[group_index].to_string(), rack_state.gated[group_index])).collect();
    types::A566 { channels, hold: rack_state.hold, nom, gated, gate_off_decibels: rack_state.gate_off_decibels, buses, error: rack_state.error.clone() }
}

/// Gives the devices of the A566 (GET /api/plugins): its eight inputs (HOST … REMOTE 2), then BUS 1 … 4.
///
/// Why: the host lists each device of each plugin. It is fast: it only reads the rack under its lock.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let rack_state = lock(rack());
    let mut device_list: Vec<wbs_plugin::Device> = rack_state
        .inputs
        .iter()
        .enumerate()
        .map(|(input_index, input)| wbs_plugin::Device {
            id: format!("ch{}", input_index + 1),
            label: NAMES[input_index].into(),
            kind: "automix-input".into(),
            on: !input.mute && !input.flow.is_empty(),
            reads: (!input.flow.is_empty()).then(|| input.flow.clone()).into_iter().collect(),
            writes: vec![pilot_flow(input_index)],
            endpoints: vec![format!("/api/a566#ch{}", input_index + 1)],
            // `input_places`: one input place, listed also while nothing is connected (XTM (Ward-Beck XTM console) issue 260)
            extra: json!({"input_places": 1, "auto": input.auto, "mute": input.mute, "group": GROUPS[input.group.min(DUCKER)], "buses": input.buses, "dialog": rack_state.mix.dialog(input_index)}),
        })
        .collect();
    device_list.extend((0..BUSES).map(|bus_index| wbs_plugin::Device {
        id: format!("bus{}", bus_index + 1),
        label: bus_label(bus_index),
        kind: "bus".into(),
        on: rack_state.outputs.len() > bus_index && rack_state.output_decibels[bus_index] > OUT_RANGE[0],
        writes: vec![bus_flow(bus_index)],
        endpoints: vec![format!("/api/a566#bus{}", bus_index + 1)],
        extra: json!({"out_db": rack_state.output_decibels[bus_index]}),
        ..Default::default()
    }));
    device_list
}

/// Applies POST /api/a566: one input (`ch`), or a bus OUTPUT (`bus`, `out_db`), or HOLD. Saves, then gives the status.
///
/// Why: the face, the parameters (IS-07, IS-12, the API card, LOGIC) and scripts change the rack through it.
/// `body::parse` reads the whole body first, so a bad key changes nothing.
pub fn post(body_fields: &Map<String, Value>) -> Result<Value, String> {
    apply(&mut lock(rack()), body::parse(body_fields)?);
    save();
    Ok(status())
}

/// Applies a typed POST body to rack `r`. Why: `post` and the tests share it.
fn apply(rack_state: &mut Rack, post_body: body::A566Post) {
    match post_body {
        body::A566Post::Channel(change) => {
            let input = &mut rack_state.inputs[change.channel - 1];
            if let Some(flow) = change.flow {
                if input.flow != flow {
                    input.flow = flow;
                    input.label.clear();
                    input.peak.clear();
                    FLOW_REVISION.fetch_add(1, Ordering::AcqRel);
                }
            }
            if let Some(sensitivity) = change.sensitivity_decibels {
                input.sensitivity_decibels = sensitivity;
            }
            if let Some(weight) = change.weight_decibels {
                input.weight_decibels = weight;
            }
            if let Some(focus) = change.focus {
                input.focus = focus;
            }
            if let Some(mute) = change.mute {
                input.mute = mute;
            }
            if let Some(auto) = change.auto {
                input.auto = auto;
            }
            if let Some(duck) = change.duck_decibels {
                input.duck_decibels = duck;
            }
            if let Some(group) = change.group {
                input.group = group as usize;
            }
            match change.buses {
                // {"n": boolean}: BUS n only (parse checked n).
                Some(body::BusesSet::Some(bus_assigns)) => {
                    for (bus_number, on) in bus_assigns {
                        input.buses[bus_number.parse::<usize>().unwrap_or(1) - 1] = on;
                    }
                }
                Some(body::BusesSet::All(all_assigns)) => {
                    input.buses = [false; BUSES];
                    for (bus_index, on) in all_assigns.into_iter().take(BUSES).enumerate() {
                        input.buses[bus_index] = on;
                    }
                }
                None => {}
            }
        }
        body::A566Post::Rack(rack_change) => {
            if let Some(hold) = rack_change.hold {
                rack_state.hold = hold;
            }
            for (group_letter, on) in rack_change.gated.into_iter().flatten() {
                if let Some(group_index) = GROUPS[..DUCKER].iter().position(|letter| *letter == group_letter) {
                    rack_state.gated[group_index] = on;
                }
            }
            if let Some(gate_off) = rack_change.gate_off_decibels {
                rack_state.gate_off_decibels = gate_off;
            }
            if let (Some(output), Some(bus_number)) = (rack_change.output_decibels, rack_change.bus) {
                rack_state.output_decibels[bus_number - 1] = output;
            }
        }
    }
}

/// Set when the rack started. Why: `start` must run only once.
static STARTED: OnceLock<()> = OnceLock::new();

/// Starts the rack: it restores the saved settings and starts the worker thread. A second call does nothing.
///
/// Why: plugin.rs calls it when the MXL engine is up, so that the rack receives and transmits again as it was saved.
pub fn start() {
    if STARTED.set(()).is_err() {
        return;
    }
    restore();
    FLOW_REVISION.fetch_add(1, Ordering::AcqRel);
    std::thread::Builder::new().name("a566".into()).spawn(worker).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that the devices list has the eight inputs, then the four buses, and the flow of BUS 4.
    #[test]
    fn devices_eight_inputs_four_buses() {
        let device_list = devices();
        let ids: Vec<&str> = device_list.iter().map(|device| device.id.as_str()).collect();
        assert_eq!(ids, ["ch1", "ch2", "ch3", "ch4", "ch5", "ch6", "ch7", "ch8", "bus1", "bus2", "bus3", "bus4"]);
        assert_eq!((device_list[0].label.as_str(), device_list[0].kind.as_str()), ("HOST", "automix-input"));
        assert_eq!(device_list[11].writes, [bus_flow(3)]);
    }

    /// A pilot tone is −18 dBFS at gain 1, follows the gain, is silent at 0, and runs on from block to block.
    #[test]
    fn a_pilot_tone_carries_the_gain() {
        let peak = |block: &[f64]| block.iter().fold(0.0_f64, |high, sample| high.max(sample.abs()));
        let pilot_block = |gain_start: f64, gain_end: f64, start_frame: u64, frame_count: usize| {
            let mut block = vec![0.0; frame_count];
            super::pilot_block(gain_start, gain_end, start_frame, &mut block);
            block
        };
        assert!((peak(&pilot_block(1.0, 1.0, 0, 480)) - PILOT_AMPLITUDE).abs() < 1e-9);
        assert!((peak(&pilot_block(0.5, 0.5, 0, 480)) - PILOT_AMPLITUDE / 2.0).abs() < 1e-9);
        assert_eq!(peak(&pilot_block(0.0, 0.0, 0, 480)), 0.0);
        let whole = pilot_block(1.0, 1.0, 0, 100);
        assert_eq!([pilot_block(1.0, 1.0, 0, 37), pilot_block(1.0, 1.0, 37, 63)].concat(), whole);
    }

    /// Checks that an input is AUTO by default, MAN without AUTO, and OFF with MUTE.
    #[test]
    fn mute_and_auto_keys() {
        let mut input = Input::new();
        assert_eq!(input.mode(), Mode::Auto, "in the automix by default");
        input.auto = false;
        assert_eq!(input.mode(), Mode::Man, "removed from the automix: straight through");
        input.mute = true;
        assert_eq!(input.mode(), Mode::Off, "MUTE wins");
    }

    /// Checks the parse of a mode, the eight names, and that the bottom of OUTPUT is off.
    #[test]
    fn modes_and_names() {
        assert_eq!(Mode::parse("AUTO"), Some(Mode::Auto));
        assert_eq!(Mode::parse("manual"), Some(Mode::Man));
        assert_eq!(Mode::parse("x"), None);
        assert_eq!(NAMES.len(), 8);
        assert_eq!(out_gain(-80.0), 0.0, "OUTPUT's bottom is off");
    }
}
