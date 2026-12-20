// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The A566 rack (MIX): an automatic microphone mixer.
//!
//! Why: the user asked for it (user, 2026-12-07: "an automatic multi-mic audio input for mixing automatically",
//! modules "HOST, SIDEKICK, then GUEST 1 2 3 4, then REMOTE 1 and REMOTE 2").
//!
//! This file holds the state of the rack, its API and its start. Other files:
//! - automix.rs: the mixer (gain sharing, DIALOG, FOCUS, the ducker).
//! - worker.rs: the thread that reads the inputs and writes the buses.
//! - store.rs: the settings in a566.json.
//! - plugin.rs: the plugin that connects the crate to the Tap host.
//!
//! Eight inputs. Each input is the first channel of an MXL flow, after its SENSITIVITY trim (−20 … +20 dB). Each
//! module has these controls (user, 2026-12-07: "a detector for dialog, and one for weight and one for focus and one
//! for reduction and a button for mute and a button for remove from automix"):
//! - DIALOG: a lamp. It comes on when a person talks into the input: the voice band (200 Hz … 4 kHz) is 9 dB above
//!   the noise floor of the input. The floor follows the lowest level, and goes up by 10 dB per second. Thus the
//!   detector learns a steady hum or fan in a few seconds, and the lamp goes off. The lamp stays on for 250 ms.
//! - WEIGHT: −20 … +10 dB. How much this input pulls the mix to itself.
//! - FOCUS: 0 … 100 %. What the automixer hears on this input: the whole band (0) or only the voice band (100 %).
//!   Thus music, rumble and hiss in a microphone get less of the mix.
//! - REDUCTION: how much the automixer has the input down now, in dB.
//! - MUTE: the input is off the mix.
//! - AUTO: lit = in the automix. Out = removed from the automix: straight through at unity.
//! - GROUP: A, B or C are three automixers. Each shares its own budget of one microphone among its inputs. X is a
//!   DUCKER (a music or ambience bed). It goes down by DUCK dB (−40 … 0, its own knob in the place of WEIGHT) while
//!   a person in A, B or C talks (DIALOG). It stays down for 2 s after, goes down in 50 ms, and comes up in 1 s.
//! - BUS 1 … 4: the mix assigns, the buses that the input is on (user, 2026-12-07: "need to be on mix assign busses
//!   and groups").
//!
//! Gain sharing uses the Dugan topology (user, 2026-12-07, the "Speech System Automatic Mixer" block diagram):
//! - The program path is clean: input → VCA → mix bus. No filter is in it.
//! - A side chain taps each input after its SENSITIVITY, × its WEIGHT (an amplitude), through its frequency
//!   weighting (FOCUS), into a level detector (rectified, 5 ms attack, 100 ms release). This gives Lᵢ.
//! - The master section adds them, and the VCA of each input gets:
//!
//! ```text
//! gᵢ = wᵢ·Lᵢ / (ε + Σₖ wₖ·Lₖ)        over the AUTO inputs of its group
//! ```
//!
//! The gains always add up to one, the same as one open microphone. One talker gets 0 dB and the others go down. Two
//! equal talkers get −6 dB each (their sum is unity). With no talker, each input gets 1/N, at the level of the room.
//! Thus the noise floor does not increase when you add microphones. In digital silence (below −80 dBFS), the gains
//! stay where the last talker left them (LAST MIC HOLD, on by default). With HOLD off, they share out evenly. Each
//! gain moves on a 2 ms ramp (no zipper noise).
//!
//! GATED (per group A … C, XTM.WBSps.ca#132): in place of the shares, a gate on each AUTO input (threshold 9 dB over
//! its noise floor, hold 0.5 s, the M467 curve), OFF ATTENUATION for a closed mic, every gain × 1/√NOM, and LAST MIC
//! ON with LAST MIC HOLD (automix.rs).
//!
//! NOM is the number of open microphones that the mix is equal to: 1 / Σ share² (1: one voice has all of it; N: all
//! are equal).
//!
//! Four transmitters, wbs-a566-bus1 … 4 ("A566 BUS n", 1 channel each): the sum of the inputs on the bus, each at
//! its gain, × the OUTPUT of the bus (−80 = OFF … +10 dB).
//!
//! API:
//! - GET  /api/a566: {channels: [{ch, name, flow, label, sens_db, weight_db, focus, mute, auto, group: "A"…"X",
//!   duck_db, buses: [bool ×4], dialog, dbfs, gain_db}] ×8, hold, nom: {A, B, C}, gated: {A, B, C}, gate_off_db,
//!   buses: [{flow, out_db, dbfs}] ×4, error}
//! - POST /api/a566: {ch: 1…8, flow?, sens_db?, weight_db?, focus?, mute?, auto?, group?, duck_db?, buses?: [bool ×4]
//!   | {"n": bool}}, or {bus: 1…4, out_db}, or {hold}, or {gated: {"A": bool, …}}, or {gate_off_db}
//!
//! The Tap keeps the settings in a566.json beside the log. types.rs and body.rs are the typed reply and POST body:
//! their JSON Schemas in schema/ give the XTM face its types (XTM.WBSps.ca#22).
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
//! let mut mics = vec![Vec::new(); INPUTS]; // an empty input has no audio
//! mics[0] = (0..4800).map(|t| 0.1 * (t as f64 * 0.13).sin()).collect(); // HOST talks, 1 kHz
//! mics[1] = vec![0.0; 4800]; // SIDEKICK is open and silent
//! let mut buses = vec![vec![0.0; 4800]; BUSES];
//! mixer.mix(&mics, &setup, true, &mut buses);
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
/// SENSITIVITY, dB (min., max.). Why: POST, the parameters and the save clamp the trim to it.
pub const SENS_RANGE: [f64; 2] = [-20.0, 20.0];
/// WEIGHT, dB (min., max.). Why: POST, the parameters and the side chain clamp the weight to it.
pub const WEIGHT_RANGE: [f64; 2] = [-20.0, 10.0];
/// The OUTPUT of a bus, dB (min. = OFF, max.). Why: POST, the parameters and `out_gain` use it.
pub const OUT_RANGE: [f64; 2] = [-80.0, 10.0];
/// The number of mix assign buses (BUS 1 … 4). Why: each bus is one transmitter flow.
pub const BUSES: usize = 4;
/// The groups: A, B and C are automixers, X is the ducker. Why: the API and the parameters give a group by its letter.
pub const GROUPS: [&str; 4] = ["A", "B", "C", "X"];
/// The index of group X (the ducker) in `GROUPS`. Why: the mixer treats each group below this index as an automixer.
pub const DUCKER: usize = 3;
/// DUCK, dB (min., max.). Why: POST, the parameters and the mixer clamp the dip to it.
pub const DUCK_RANGE: [f64; 2] = [-40.0, 0.0];
/// Gives the MXL flow id of bus `j` (0 … 3): "wbs-a566-bus<j+1>". Why: the worker writes it, and the signal path and
/// the devices find a bus by it.
pub fn bus_flow(j: usize) -> String {
    format!("wbs-a566-bus{}", j + 1)
}
/// Gives the label of bus `j` (0 … 3): "A566 BUS <j+1>". Why: the router and the meters show this label.
fn bus_label(j: usize) -> String {
    format!("A566 BUS {}", j + 1)
}
/// The sample rate of the rack, Hz. Why: the mixer and the output flows run at 48 kHz.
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
    /// SENSITIVITY, dB.
    pub sens_db: f64,
    /// WEIGHT, dB.
    pub weight_db: f64,
    /// FOCUS, 0 … 1.
    pub focus: f64,
    /// Off the mix (CH ON out).
    pub mute: bool,
    /// In the automix (false: removed from it, straight through).
    pub auto: bool,
    /// 0 … 2 = A … C, 3 = X (DUCKER).
    pub group: usize,
    /// The dip of a DUCKER, dB.
    pub duck_db: f64,
    /// On BUS 1 … 4.
    pub buses: [bool; BUSES],
    /// The peak of the input after SENSITIVITY, for the meter.
    peak: Vec<f32>,
    /// The SENSITIVITY gain of the last block (the start of the next ramp).
    gs: f64,
}

impl Input {
    /// Makes an input with the defaults: no flow, 0 dB, FOCUS 50 %, AUTO, group A, on BUS 1. Why: the rack starts so.
    pub fn new() -> Input {
        Input { flow: String::new(), label: String::new(), sens_db: 0.0, weight_db: 0.0, focus: 0.5, mute: false, auto: true, group: 0, duck_db: -15.0, buses: [true, false, false, false], peak: Vec::new(), gs: 1.0 }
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
    out_db: [f64; BUSES],
    out_peak: Vec<Vec<f32>>,
    outs: Vec<Arc<MxlFlow>>,
    /// GATED (true) or SHARING, each group A … C.
    gated: [bool; DUCKER],
    /// GATED: OFF ATTENUATION, dB.
    gate_off_db: f64,
    error: String,
}

/// Gives the state of the rack. Why: one state for the API and the worker thread.
fn rack() -> &'static Mutex<Rack> {
    static S: OnceLock<Mutex<Rack>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Rack::new()))
}

impl Rack {
    /// Makes the rack as it starts: eight inputs with their defaults, HOLD on, each OUTPUT at 0 dB.
    ///
    /// Why: `rack()` makes the one rack from it, and the tests make their own.
    fn new() -> Rack {
        Rack { inputs: (0..INPUTS).map(|_| Input::new()).collect(), mix: AutoMix::default(), hold: true, out_db: [0.0; BUSES], out_peak: vec![Vec::new(); BUSES], outs: Vec::new(), gated: [false; DUCKER], gate_off_db: GATE_OFF_DECIBELS, error: String::new() }
    }
}

/// The revision of the inputs' flows. Why: POST adds 1 when a flow changes, and the worker then opens the new flows.
static REV: AtomicU64 = AtomicU64::new(0);

/// Gives a peak in dBFS, to 0.1 dB (−120 for silence). Why: GET /api/a566 shows the levels in dBFS.
fn db(v: f32) -> f64 {
    if v > 1e-6 { (20.0 * v.log10() as f64 * 10.0).round() / 10.0 } else { -120.0 }
}

/// Gives the GET /api/a566 reply: the inputs, HOLD, NOM of each group, the buses and the error.
///
/// Why: the face polls it, and the signal path and the parameters read it.
pub fn status() -> Value {
    serde_json::to_value(reply(&lock(rack()))).unwrap_or(Value::Null)
}

/// Gives the typed reply of rack `r` (types.rs). Why: `status` sends it, and the tests compare it with the old JSON.
fn reply(r: &Rack) -> types::A566 {
    let groups = [types::Group::A, types::Group::B, types::Group::C, types::Group::X];
    let channels = r
        .inputs
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let g = r.mix.gain[k];
            types::AmCh { ch: k + 1, name: NAMES[k].into(), flow: s.flow.clone(), label: s.label.clone(), sens_db: s.sens_db, weight_db: s.weight_db,
                focus: s.focus, mute: s.mute, auto: s.auto, group: groups[s.group.min(DUCKER)], duck_db: s.duck_db, buses: s.buses, dialog: r.mix.dialog(k), dbfs: db(s.peak.first().copied().unwrap_or(0.0)),
                gain_db: if g > 1e-6 { (20.0 * g.log10() * 10.0).round() / 10.0 } else { -120.0 } }
        })
        .collect();
    let group: [usize; INPUTS] = std::array::from_fn(|i| r.inputs[i].group);
    let nom = (0..DUCKER).map(|g| (GROUPS[g].to_string(), (r.mix.open_microphones(&group, g) * 10.0).round() / 10.0)).collect();
    let buses = (0..BUSES)
        .map(|j| types::Bus { flow: bus_flow(j), out_db: r.out_db[j], dbfs: db(r.out_peak[j].first().copied().unwrap_or(0.0)) })
        .collect();
    let gated = (0..DUCKER).map(|g| (GROUPS[g].to_string(), r.gated[g])).collect();
    types::A566 { channels, hold: r.hold, nom, gated, gate_off_db: r.gate_off_db, buses, error: r.error.clone() }
}

/// Gives the devices of the A566 (GET /api/plugins): its eight inputs (HOST … REMOTE 2), then BUS 1 … 4.
///
/// Why: the host lists each device of each plugin. It is fast: it only reads the rack under its lock.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let r = lock(rack());
    let mut v: Vec<wbs_plugin::Device> = r
        .inputs
        .iter()
        .enumerate()
        .map(|(k, s)| wbs_plugin::Device {
            id: format!("ch{}", k + 1),
            label: NAMES[k].into(),
            kind: "automix-input".into(),
            on: !s.mute && !s.flow.is_empty(),
            reads: (!s.flow.is_empty()).then(|| s.flow.clone()).into_iter().collect(),
            endpoints: vec![format!("/api/a566#ch{}", k + 1)],
            extra: json!({"auto": s.auto, "mute": s.mute, "group": GROUPS[s.group.min(DUCKER)], "buses": s.buses, "dialog": r.mix.dialog(k)}),
            ..Default::default()
        })
        .collect();
    v.extend((0..BUSES).map(|j| wbs_plugin::Device {
        id: format!("bus{}", j + 1),
        label: bus_label(j),
        kind: "bus".into(),
        on: r.outs.len() > j && r.out_db[j] > OUT_RANGE[0],
        writes: vec![bus_flow(j)],
        endpoints: vec![format!("/api/a566#bus{}", j + 1)],
        extra: json!({"out_db": r.out_db[j]}),
        ..Default::default()
    }));
    v
}

/// Applies POST /api/a566: one input (`ch`), or a bus OUTPUT (`bus`, `out_db`), or HOLD. Saves, then gives the status.
///
/// Why: the face, the parameters (IS-07, IS-12, the API card, LOGIC) and scripts change the rack through it.
/// `body::parse` reads the whole body first, so a bad key changes nothing.
pub fn post(d: &Map<String, Value>) -> Result<Value, String> {
    apply(&mut lock(rack()), body::parse(d)?);
    save();
    Ok(status())
}

/// Applies a typed POST body to rack `r`. Why: `post` and the tests share it.
fn apply(r: &mut Rack, b: body::A566Post) {
    match b {
        body::A566Post::Ch(c) => {
            let s = &mut r.inputs[c.ch - 1];
            if let Some(f) = c.flow {
                if s.flow != f {
                    s.flow = f;
                    s.label.clear();
                    s.peak.clear();
                    REV.fetch_add(1, Ordering::AcqRel);
                }
            }
            if let Some(x) = c.sens_db {
                s.sens_db = x;
            }
            if let Some(x) = c.weight_db {
                s.weight_db = x;
            }
            if let Some(x) = c.focus {
                s.focus = x;
            }
            if let Some(x) = c.mute {
                s.mute = x;
            }
            if let Some(x) = c.auto {
                s.auto = x;
            }
            if let Some(x) = c.duck_db {
                s.duck_db = x;
            }
            if let Some(g) = c.group {
                s.group = g as usize;
            }
            match c.buses {
                // {"n": bool}: BUS n only (parse checked n).
                Some(body::BusesSet::Some(m)) => {
                    for (n, x) in m {
                        s.buses[n.parse::<usize>().unwrap_or(1) - 1] = x;
                    }
                }
                Some(body::BusesSet::All(a)) => {
                    s.buses = [false; BUSES];
                    for (j, x) in a.into_iter().take(BUSES).enumerate() {
                        s.buses[j] = x;
                    }
                }
                None => {}
            }
        }
        body::A566Post::Rack(k) => {
            if let Some(h) = k.hold {
                r.hold = h;
            }
            for (g, on) in k.gated.into_iter().flatten() {
                if let Some(j) = GROUPS[..DUCKER].iter().position(|x| *x == g) {
                    r.gated[j] = on;
                }
            }
            if let Some(x) = k.gate_off_db {
                r.gate_off_db = x;
            }
            if let (Some(x), Some(j)) = (k.out_db, k.bus) {
                r.out_db[j - 1] = x;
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
    REV.fetch_add(1, Ordering::AcqRel);
    std::thread::Builder::new().name("a566".into()).spawn(worker).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that the devices list has the eight inputs, then the four buses, and the flow of BUS 4.
    #[test]
    fn devices_eight_inputs_four_buses() {
        let d = devices();
        let ids: Vec<&str> = d.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["ch1", "ch2", "ch3", "ch4", "ch5", "ch6", "ch7", "ch8", "bus1", "bus2", "bus3", "bus4"]);
        assert_eq!((d[0].label.as_str(), d[0].kind.as_str()), ("HOST", "automix-input"));
        assert_eq!(d[11].writes, [bus_flow(3)]);
    }

    /// Checks that an input is AUTO by default, MAN without AUTO, and OFF with MUTE.
    #[test]
    fn mute_and_auto_keys() {
        let mut s = Input::new();
        assert_eq!(s.mode(), Mode::Auto, "in the automix by default");
        s.auto = false;
        assert_eq!(s.mode(), Mode::Man, "removed from the automix: straight through");
        s.mute = true;
        assert_eq!(s.mode(), Mode::Off, "MUTE wins");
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
