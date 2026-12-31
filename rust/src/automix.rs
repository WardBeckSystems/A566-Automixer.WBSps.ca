// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The automatic mixer: gain sharing (Dugan) or GATED, DIALOG, FOCUS, the ducker and the bus assigns, one block at a time.
//!
//! GATED (per group, XTM.WBSps.ca#132, the DSP (Digital Signal Processing) audit of 2026-12-13:
//! "panels and press conferences where mics should open and close clearly, last mic left on, NOM attenuation"):
//! in place of the shares, each AUTO input of the group has a gate.
//! - THRESHOLD: the voice band 9 decibels over the input's own adaptive noise floor (the DIALOG detector). The gate's
//!   detector holds that ratio (up to 20 decibels over the threshold) for HOLD (0.5 seconds), then lets it fall (RELEASE
//!   0.1 seconds: closed about 0.46 seconds after the hold).
//! - The gate curve is the M467's soft S-curve: p = 1 / (1 + e^(−0.75·(decibels over the threshold))). The gain goes
//!   from OFF ATTENUATION (−15 decibels by default, −80 … 0) at p = 0 to unity at p = 1.
//! - NOM (Number of Open Microphones) attenuation: every gain of the group × 1/√NOM, NOM being the number of open gates. That is
//!   −10·log10(NOM) decibels: two talkers open, each −3 decibels, and the sum stays at the level of one open microphone.
//! - "LAST MIC ON" (with "LAST MIC HOLD"): when every gate of the group has closed, the last one opened stays open.
//!
//! Why a separate file: the mixer is pure signal processing, without the API (Application Programming Interface), the threads or the files. The tests can
//! run it on test signals. worker.rs calls `AutoMix::mix` for each block; lib.rs reads the shares, the gains and NOM.

use crate::{BUSES, DUCKER, DUCK_RANGE, INPUTS, OUT_RANGE, RATE};

/// The time that the ducker stays down after the last talker stops, in seconds.
const DUCK_HOLD_SECONDS: f64 = 2.0;
/// The time that the ducker takes to go down, in seconds.
const DUCK_ATTACK_SECONDS: f64 = 0.05;
/// The time that the ducker takes to come back up, in seconds.
const DUCK_RELEASE_SECONDS: f64 = 1.0;
/// The time constant of the voice band power detector (for DIALOG), in seconds.
const DETECTOR_SECONDS: f64 = 0.02;
/// The attack of the side chain level detector (rectified), in seconds.
const LEVEL_ATTACK_SECONDS: f64 = 0.005;
/// The release of the side chain level detector, in seconds.
const LEVEL_RELEASE_SECONDS: f64 = 0.1;
/// The ε in the divider of the gain sharing. Why: it prevents a division by zero.
const EPSILON: f64 = 1e-9;
/// The time constant of the gain ramp, in seconds. Why: a ramp prevents zipper noise.
const RAMP_SECONDS: f64 = 0.002;
/// The mean level below which the room is silent (−80 dBFS). Then the gains hold, or they share out evenly.
const SILENCE: f64 = 1e-4;
/// DIALOG: the voice band must be this much above the noise floor (power ratio, 9 decibels).
const DIALOG_OVER: f64 = 7.943;
/// DIALOG: the voice band must be above this power (about −70 dBFS).
const DIALOG_MINIMUM: f64 = 1e-7;
/// The time that DIALOG stays lit after the voice stops, in seconds.
const DIALOG_HOLD_SECONDS: f64 = 0.25;
/// The rate at which the noise floor goes up, in decibels per second. The floor goes down at once.
const FLOOR_RISE_DECIBELS_PER_SECOND: f64 = 10.0;
/// The minimum noise floor (−90 dBFS). Why: from this floor, the detector learns a steady sound in a few seconds.
const FLOOR_MINIMUM: f64 = 1e-9;
/// The voice band (high-pass, low-pass), hertz.
const VOICE_BAND_HERTZ: [f64; 2] = [200.0, 4000.0];
/// GATED: the threshold, decibels of voice band over the input's noise floor. Why: the same 9 decibels as DIALOG.
const GATE_OVER_DECIBELS: f64 = 9.0;
/// GATED: the hold of the gate's detector after the voice falls under the threshold, in seconds. Why: a gate must not chatter
/// between words.
const GATE_HOLD_SECONDS: f64 = 0.5;
/// GATED: the release of the gate's detector after the hold (time constant), in seconds. From its ceiling it closes in
/// about 0.46 seconds.
const GATE_RELEASE_SECONDS: f64 = 0.1;
/// GATED: the ceiling of the gate's detector, decibels over the threshold. Why: a loud talker must not hold the gate
/// open for seconds of release; 20 decibels over, the curve is fully open (1 − 3·10⁻⁷).
const GATE_CEILING_DECIBELS: f64 = 20.0;
/// GATED: the attack of the gate's detector, in seconds (the M467's 1 millisecond).
const GATE_ATTACK_SECONDS: f64 = 0.001;
/// GATED: the slope of the M467's S-curve, per decibels over the threshold. Why: the same curve as the M467 gate.
const GATE_CURVE: f64 = 0.75;
/// GATED: OFF ATTENUATION, decibels (minimum., maximum.). Why: a closed microphone is down, not out (the room stays).
pub const GATE_OFF_RANGE: [f64; 2] = [-80.0, 0.0];
/// GATED: the OFF ATTENUATION at the start, decibels.
pub const GATE_OFF_DECIBELS: f64 = -15.0;

/// A second-order filter section (the RBJ (Robert Bristow-Johnson) cookbook), direct form I.
///
/// Why: the side chain uses a high-pass and a low-pass section to find the voice band for DIALOG and FOCUS.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    feedforward: [f64; 3],
    feedback: [f64; 2],
    input_history: [f64; 2],
    output_history: [f64; 2],
}

impl Biquad {
    /// Makes a Butterworth high-pass (`high_pass`) or low-pass section at `corner_hertz`. Why: `AutoMix::new` makes the voice band.
    fn butterworth_section(high_pass: bool, corner_hertz: f64, rate: f64) -> Biquad {
        let angular_frequency = 2.0 * std::f64::consts::PI * corner_hertz / rate;
        let (cosine, alpha) = (angular_frequency.cos(), angular_frequency.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        let normaliser = 1.0 + alpha;
        let numerator = if high_pass { [(1.0 + cosine) / 2.0, -(1.0 + cosine), (1.0 + cosine) / 2.0] } else { [(1.0 - cosine) / 2.0, 1.0 - cosine, (1.0 - cosine) / 2.0] };
        Biquad { feedforward: [numerator[0] / normaliser, numerator[1] / normaliser, numerator[2] / normaliser], feedback: [-2.0 * cosine / normaliser, (1.0 - alpha) / normaliser], ..Default::default() }
    }
    /// Filters one sample. Why: the side chain filters each sample of each input.
    fn run(&mut self, sample: f64) -> f64 {
        let output = self.feedforward[0] * sample + self.feedforward[1] * self.input_history[0] + self.feedforward[2] * self.input_history[1] - self.feedback[0] * self.output_history[0] - self.feedback[1] * self.output_history[1];
        self.input_history = [sample, self.input_history[0]];
        self.output_history = [output, self.output_history[0]];
        output
    }
}

/// What the mixer does with an input: AUTO (gain sharing), MAN (unity, out of the automix) or OFF (muted).
///
/// Why: MUTE and AUTO on the face give one mode, and the mixer uses only the mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// In the automix: the gain is its share of the mix.
    Auto,
    /// Out of the automix: straight through at unity.
    Man,
    /// Muted: off the mix.
    Off,
}

impl Mode {
    /// Reads a mode from text ("auto", "man" or "manual", "off"). Why: callers that get the mode as text use it.
    pub fn parse(text: &str) -> Option<Mode> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Mode::Auto),
            "man" | "manual" => Some(Mode::Man),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }
    /// Gives the mode as text. Why: the reverse of `parse`, for callers that show the mode.
    pub fn as_text(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Man => "man",
            Mode::Off => "off",
        }
    }
}

/// Gives the amplitude of `decibels` decibels. Why: the trims, the weights and the dips are set in decibels.
pub(crate) fn decibels_to_gain(decibels: f64) -> f64 {
    10f64.powf(decibels / 20.0)
}
/// Gives the gain of a bus OUTPUT of `decibels` decibels. The bottom of the range (−80 decibels) is off (0).
///
/// Why: the worker sets the level of each bus with it, and OFF must be silence.
pub fn out_gain(decibels: f64) -> f64 {
    if decibels <= OUT_RANGE[0] { 0.0 } else { decibels_to_gain(decibels.min(OUT_RANGE[1])) }
}

/// The state of the automatic mixer: what the detector of each input found, and the last shares.
///
/// Why: the detectors and the gains must continue from one block to the next. The worker keeps one `AutoMix`.
#[derive(Clone)]
pub struct AutoMix {
    /// The level Lᵢ of each input, followed (what the automixer hears: FOCUS sets the mix of the whole band and the
    /// voice band).
    pub envelope: [f64; INPUTS],
    level_attack: f64,
    level_release: f64,
    /// The voice band power of each input, followed.
    pub voice: [f64; INPUTS],
    /// The noise floor of each input (voice band power).
    pub floor: [f64; INPUTS],
    /// DIALOG: the number of samples that it stays lit.
    hang: [usize; INPUTS],
    band: [[Biquad; 2]; INPUTS],
    /// The share of the mix of each input (AUTO inputs only; the shares of a group add up to one).
    pub share: [f64; INPUTS],
    /// The gain of each input now (ramped to its target).
    pub gain: [f64; INPUTS],
    /// The gain of each DUCKER input now.
    pub duck: [f64; INPUTS],
    /// The number of samples left in the hold of the ducker after the last talker in A, B or C.
    duck_hang: usize,
    detector_coefficient: f64,
    ramp: f64,
    rise: f64,
    dialog_hold_samples: usize,
    duck_hold_samples: usize,
    duck_attack: f64,
    duck_release: f64,
    /// GATED: the held voice-over-floor ratio of each input (power).
    pub gate: [f64; INPUTS],
    /// GATED: the samples left in each gate's hold.
    gate_held: [usize; INPUTS],
    /// GATED: the position of each gate on the M467 curve, 0 (closed) … 1 (open).
    pub gate_position: [f64; INPUTS],
    /// GATED: the last input opened in each group ("LAST MIC ON").
    pub last: [Option<usize>; DUCKER],
    /// GATED: which groups were gated at the last block, and their open gates (NOM).
    gated: [bool; DUCKER],
    open_count: [usize; DUCKER],
    gate_attack: f64,
    gate_release: f64,
    gate_hold_samples: usize,
}

/// The settings of each input that the automixer uses.
///
/// Why: the worker makes it from the state of the rack for each block. Then the mixer needs no lock.
#[derive(Clone)]
pub struct Setup {
    /// WEIGHT as an amplitude.
    pub weight: [f64; INPUTS],
    /// FOCUS, 0 (the whole band) … 1 (only the voice band).
    pub focus: [f64; INPUTS],
    /// AUTO, MAN or OFF.
    pub mode: [Mode; INPUTS],
    /// 0 … 2 = A … C, 3 = X (DUCKER).
    pub group: [usize; INPUTS],
    /// DUCK, decibels: how far an input of group X goes down.
    pub duck_decibels: [f64; INPUTS],
    /// The buses that each input is on, BUS 1 … 4.
    pub assign: [[bool; BUSES]; INPUTS],
    /// GATED (true) or gain SHARING (false), for each group A … C.
    pub gated: [bool; DUCKER],
    /// GATED: OFF ATTENUATION, decibels.
    pub gate_off_decibels: f64,
}

/// Each input: weight 0 decibels, FOCUS 50 %, AUTO, group A, DUCK −15 decibels, on BUS 1. Why: the tests start from it.
impl Default for Setup {
    fn default() -> Setup {
        Setup { weight: [1.0; INPUTS], focus: [0.5; INPUTS], mode: [Mode::Auto; INPUTS], group: [0; INPUTS], duck_decibels: [-15.0; INPUTS], assign: [[true, false, false, false]; INPUTS], gated: [false; DUCKER], gate_off_decibels: GATE_OFF_DECIBELS }
    }
}

/// A mixer at 48 kilohertz. Why: the rack runs at `RATE`.
impl Default for AutoMix {
    fn default() -> AutoMix {
        AutoMix::new(RATE)
    }
}

/// Gives the inputs that `is_in` takes, in order, in the array `room`. Why: the audio thread allocates nothing.
fn chosen(room: &mut [usize; INPUTS], is_in: impl Fn(usize) -> bool) -> &[usize] {
    let count = room.iter_mut().zip((0..INPUTS).filter(|input| is_in(*input))).map(|(place, input)| *place = input).count();
    &room[..count]
}

impl AutoMix {
    /// Makes a mixer for `rate` hertz: it works out each time constant for that rate. Why: the coefficients depend on the rate.
    pub fn new(rate: u32) -> AutoMix {
        let sample_rate = rate as f64;
        let band = [Biquad::butterworth_section(true, VOICE_BAND_HERTZ[0], sample_rate), Biquad::butterworth_section(false, VOICE_BAND_HERTZ[1], sample_rate)];
        AutoMix {
            envelope: [0.0; INPUTS],
            voice: [0.0; INPUTS],
            floor: [1.0; INPUTS],
            hang: [0; INPUTS],
            band: [band; INPUTS],
            share: [0.0; INPUTS],
            gain: [0.0; INPUTS],
            duck: [1.0; INPUTS],
            duck_hang: 0,
            level_attack: 1.0 - (-1.0 / (LEVEL_ATTACK_SECONDS * sample_rate)).exp(),
            level_release: 1.0 - (-1.0 / (LEVEL_RELEASE_SECONDS * sample_rate)).exp(),
            duck_hold_samples: (DUCK_HOLD_SECONDS * sample_rate) as usize,
            duck_attack: 1.0 - (-1.0 / (DUCK_ATTACK_SECONDS * sample_rate)).exp(),
            duck_release: 1.0 - (-1.0 / (DUCK_RELEASE_SECONDS * sample_rate)).exp(),
            detector_coefficient: 1.0 - (-1.0 / (DETECTOR_SECONDS * sample_rate)).exp(),
            ramp: 1.0 - (-1.0 / (RAMP_SECONDS * sample_rate)).exp(),
            rise: 10f64.powf(FLOOR_RISE_DECIBELS_PER_SECOND / 10.0 / sample_rate),
            dialog_hold_samples: (DIALOG_HOLD_SECONDS * sample_rate) as usize,
            gate: [0.0; INPUTS],
            gate_held: [0; INPUTS],
            gate_position: [0.0; INPUTS],
            last: [None; DUCKER],
            gated: [false; DUCKER],
            open_count: [0; DUCKER],
            gate_attack: 1.0 - (-1.0 / (GATE_ATTACK_SECONDS * sample_rate)).exp(),
            gate_release: (-1.0 / (GATE_RELEASE_SECONDS * sample_rate)).exp(),
            gate_hold_samples: (GATE_HOLD_SECONDS * sample_rate) as usize,
        }
    }

    /// Calculates the shares for this moment. `weights`: the weight of each input (amplitude). `open`: audio comes in on the
    /// input.
    ///
    /// Why: each group of AUTO inputs shares one open microphone. Other inputs get no share.
    pub fn shares(&mut self, weights: &[f64; INPUTS], mode: &[Mode; INPUTS], group: &[usize; INPUTS], open: &[bool; INPUTS], hold: bool) {
        self.gates(&Setup { weight: *weights, mode: *mode, group: *group, ..Setup::default() }, open, hold);
    }

    /// Calculates the target gain of each AUTO input: its share (SHARING groups) or its gate (GATED groups).
    ///
    /// Why: `mix` calls it each 16 samples with the whole setup; `shares` is the SHARING-only entry of the tests.
    fn gates(&mut self, setup: &Setup, open: &[bool; INPUTS], hold: bool) {
        let (weights, mode, group) = (&setup.weight, &setup.mode, &setup.group);
        let mut shares = self.share;
        self.gated = setup.gated;
        for group_index in 0..DUCKER {
            let mut room = [0; INPUTS];
            let auto = chosen(&mut room, |input| group[input] == group_index && mode[input] == Mode::Auto && open[input]);
            if setup.gated[group_index] {
                self.gated_shares(group_index, auto, setup.gate_off_decibels, hold, &mut shares);
            } else {
                self.group_shares(auto, weights, hold, &mut shares);
            }
        }
        for input in 0..INPUTS {
            if group[input] >= DUCKER || mode[input] != Mode::Auto || !open[input] {
                shares[input] = 0.0;
            }
        }
        self.share = shares;
    }

    /// Calculates the shares of one group into `shares`. `auto`: the AUTO inputs of the group that have audio.
    ///
    /// Why: each group has its own budget of one open microphone. In silence, "LAST MIC HOLD" keeps the shares.
    fn group_shares(&self, auto: &[usize], weights: &[f64; INPUTS], hold: bool, shares: &mut [f64; INPUTS]) {
        let total: f64 = auto.iter().map(|&input| weights[input] * self.envelope[input]).sum();
        let talker_count = auto.len();
        if talker_count == 0 {
            return;
        }
        // The mean level of the AUTO inputs (without weights) tells if a person talks.
        let mean = auto.iter().map(|&input| self.envelope[input]).sum::<f64>() / talker_count as f64;
        if mean < SILENCE || total <= 0.0 {
            let held: f64 = auto.iter().map(|&input| self.share[input]).sum();
            if hold && held > 0.5 {
                // The last talker keeps the share. The shares are normalised again: an input that left gives its share back.
                for &input in auto {
                    shares[input] = self.share[input] / held;
                }
            } else {
                for &input in auto {
                    shares[input] = 1.0 / talker_count as f64;
                }
            }
        } else {
            for &input in auto {
                shares[input] = weights[input] * self.envelope[input] / (EPSILON + total);
            }
        }
    }

    /// Calculates the gains of one GATED group `group_index` into `shares`: each gate on the M467 curve between OFF ATTENUATION and
    /// unity, "LAST MIC ON", all × 1/√NOM.
    ///
    /// Why: a gated automixer opens and closes microphones clearly; NOM keeps the sum at the level of one open microphone.
    fn gated_shares(&mut self, group_index: usize, auto: &[usize], off_decibels: f64, hold: bool, shares: &mut [f64; INPUTS]) {
        let off = decibels_to_gain(off_decibels.clamp(GATE_OFF_RANGE[0], GATE_OFF_RANGE[1]));
        let mut room = [0; INPUTS];
        let open = chosen(&mut room, |input| auto.contains(&input) && self.gate_position[input] > 0.5);
        if let Some(&loudest) = open.iter().max_by(|&&first, &&second| self.gate[first].total_cmp(&self.gate[second])) {
            if self.last[group_index].is_none_or(|last| !open.contains(&last)) {
                self.last[group_index] = Some(loudest);
            }
        }
        // "LAST MIC ON": nobody open, the last one opened (still an AUTO input of the group) stays fully open.
        let keep = if open.is_empty() && hold { self.last[group_index].filter(|last| auto.contains(last)) } else { None };
        let open_microphones = (open.len() + keep.is_some() as usize).max(1);
        self.open_count[group_index] = open.len() + keep.is_some() as usize;
        let attenuation = 1.0 / (open_microphones as f64).sqrt();
        for &input in auto {
            let position = if Some(input) == keep { 1.0 } else { self.gate_position[input] };
            shares[input] = (off + (1.0 - off) * position) * attenuation;
        }
    }

    /// Tells if a person talks into input `input` now (DIALOG). Why: the lamp, the devices and the ducker use it.
    pub fn dialog(&self, input: usize) -> bool {
        self.hang[input] > 0
    }

    /// Mixes one block onto the buses `out` (each bus as long as the block). `inputs[input]`: input `input` after SENSITIVITY
    /// (empty: no audio).
    ///
    /// Why: this is the program path and the side chain of the rack. The shares are calculated each 16 samples,
    /// because the detector is slower than that.
    pub fn mix(&mut self, inputs: &[Vec<f64>], setup: &Setup, hold: bool, out: &mut [Vec<f64>]) {
        let open: [bool; INPUTS] = std::array::from_fn(|input| inputs.get(input).is_some_and(|samples| !samples.is_empty()));
        let (focus, mode) = (&setup.focus, &setup.mode);
        let sample_count = out.first().map_or(0, Vec::len);
        let duck_to: [f64; INPUTS] = std::array::from_fn(|input| decibels_to_gain(setup.duck_decibels[input].clamp(DUCK_RANGE[0], DUCK_RANGE[1])));
        for sample_index in 0..sample_count {
            for input in 0..INPUTS {
                if open[input] {
                    let sample = inputs[input][sample_index];
                    let high_passed = self.band[input][0].run(sample);
                    let voice_band = self.band[input][1].run(high_passed);
                    self.voice[input] += (voice_band * voice_band - self.voice[input]) * self.detector_coefficient;
                    let focus_amount = focus[input].clamp(0.0, 1.0);
                    let detected = sample + (voice_band - sample) * focus_amount;
                    let magnitude = detected.abs();
                    self.envelope[input] += (magnitude - self.envelope[input]) * if magnitude > self.envelope[input] { self.level_attack } else { self.level_release };
                    // The noise floor goes down at once and up slowly.
                    self.floor[input] = if self.voice[input] < self.floor[input] { self.voice[input].max(FLOOR_MINIMUM) } else { self.floor[input] * self.rise };
                    if self.voice[input] > DIALOG_MINIMUM && self.voice[input] > self.floor[input] * DIALOG_OVER {
                        self.hang[input] = self.dialog_hold_samples;
                    } else if self.hang[input] > 0 {
                        self.hang[input] -= 1;
                    }
                    if setup.group[input] < DUCKER && setup.gated[setup.group[input]] {
                        self.gate_detect(input);
                    }
                } else {
                    self.envelope[input] = 0.0;
                    self.voice[input] = 0.0;
                    self.hang[input] = 0;
                    self.gate[input] = 0.0;
                    self.gate_position[input] = 0.0;
                }
            }
            if sample_index % 16 == 0 {
                self.gates(setup, &open, hold);
            }
            // The DUCKER goes down while a person in A, B or C talks (and is not muted). It stays down `DUCK_HOLD_SECONDS` after.
            if (0..INPUTS).any(|input| setup.group[input] < DUCKER && mode[input] != Mode::Off && self.hang[input] > 0) {
                self.duck_hang = self.duck_hold_samples;
            } else if self.duck_hang > 0 {
                self.duck_hang -= 1;
            }
            for bus in out.iter_mut() {
                bus[sample_index] = 0.0;
            }
            for input in 0..INPUTS {
                let ducker = setup.group[input] >= DUCKER;
                if ducker {
                    let to = if self.duck_hang > 0 { duck_to[input] } else { 1.0 };
                    self.duck[input] += (to - self.duck[input]) * if to < self.duck[input] { self.duck_attack } else { self.duck_release };
                } else {
                    self.duck[input] = 1.0;
                }
                let target = match mode[input] {
                    _ if !open[input] => 0.0,
                    Mode::Off => 0.0,
                    Mode::Man => 1.0,
                    Mode::Auto if ducker => self.duck[input],
                    Mode::Auto => self.share[input],
                };
                self.gain[input] += (target - self.gain[input]) * self.ramp;
                if open[input] {
                    let sample = inputs[input][sample_index] * self.gain[input];
                    for (bus_index, bus) in out.iter_mut().enumerate() {
                        if setup.assign[input].get(bus_index).copied().unwrap_or(false) {
                            bus[sample_index] += sample;
                        }
                    }
                }
            }
        }
    }

    /// Runs the gate detector of input `input` for one sample: the voice-over-floor ratio with attack, HOLD and RELEASE,
    /// and its place on the M467 curve.
    ///
    /// Why: GATED groups open and close their microphones on it.
    fn gate_detect(&mut self, input: usize) {
        let ceiling = 10f64.powf((GATE_OVER_DECIBELS + GATE_CEILING_DECIBELS) / 10.0);
        let ratio = if self.voice[input] > DIALOG_MINIMUM { (self.voice[input] / self.floor[input].max(FLOOR_MINIMUM)).min(ceiling) } else { 0.0 };
        if ratio > self.gate[input] {
            self.gate[input] += (ratio - self.gate[input]) * self.gate_attack;
        } else if self.gate_held[input] > 0 {
            self.gate_held[input] -= 1;
        } else {
            self.gate[input] *= self.gate_release;
        }
        if ratio >= DIALOG_OVER {
            self.gate_held[input] = self.gate_hold_samples;
        }
        let over = if self.gate[input] > 1e-12 { 10.0 * self.gate[input].log10() - GATE_OVER_DECIBELS } else { -120.0 };
        self.gate_position[input] = 1.0 / (1.0 + (-GATE_CURVE * over).exp());
    }

    /// Gives NOM of group `group_index`: the number of open microphones that its mix is equal to, 1 / Σ share² (0 with no open
    /// AUTO input).
    ///
    /// Why: GET /api/a566 shows it for each group.
    pub fn open_microphones(&self, group: &[usize; INPUTS], group_index: usize) -> f64 {
        if self.gated.get(group_index).copied().unwrap_or(false) {
            return self.open_count[group_index] as f64;
        }
        let sum_of_squares: f64 = (0..INPUTS).filter(|&input| group[input] == group_index).map(|input| self.share[input] * self.share[input]).sum();
        if sum_of_squares > 0.0 { 1.0 / sum_of_squares } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNITY_WEIGHTS: [f64; INPUTS] = [1.0; INPUTS];
    const AUTO: [Mode; INPUTS] = [Mode::Auto; INPUTS];
    const NO_FOCUS: [f64; INPUTS] = [0.0; INPUTS];

    /// Mixes with each input in group A on BUS 1, and gives BUS 1. Why: most tests need only one bus.
    fn mono(mixer: &mut AutoMix, inputs: &[Vec<f64>], weights: &[f64; INPUTS], focus: &[f64; INPUTS], mode: &[Mode; INPUTS], hold: bool, out: &mut Vec<f64>) {
        let setup = Setup { weight: *weights, focus: *focus, mode: *mode, ..Setup::default() };
        let mut buses = vec![vec![0.0; out.len()]; BUSES];
        mixer.mix(inputs, &setup, hold, &mut buses);
        *out = buses.swap_remove(0);
    }

    /// Gives `sample_count` samples of a tone of amplitude `amplitude`. Why: the tests need a test signal.
    fn tone(sample_count: usize, amplitude: f64) -> Vec<f64> {
        (0..sample_count).map(|sample_index| amplitude * (sample_index as f64 * 0.13).sin()).collect()
    }

    /// Checks that one talker gets nearly all of the mix, and that the shares add up to one (NOM 1).
    #[test]
    fn one_talker_takes_the_mix() {
        let mut mixer = AutoMix::default();
        let sample_count = 9600;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| tone(sample_count, 0.001)).collect(); // the room
        inputs[2] = tone(sample_count, 0.5); // GUEST 1 talks
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        assert!(mixer.share[2] > 0.98, "the talker has nearly all of it: {}", mixer.share[2]);
        assert!((mixer.share.iter().sum::<f64>() - 1.0).abs() < 1e-6, "the shares add up to one");
        assert!(mixer.gain[2] > 0.98 && mixer.gain[0] < 0.05, "talker open, the rest down");
        assert!((mixer.open_microphones(&[0; INPUTS], 0) - 1.0).abs() < 0.05, "NOM 1");
    }

    /// Checks that two equal talkers get −6 decibels each (NOM 2), and that an input without audio has no share.
    #[test]
    fn two_talkers_share_evenly() {
        let mut mixer = AutoMix::default();
        let sample_count = 9600;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        inputs[0] = tone(sample_count, 0.3);
        inputs[1] = tone(sample_count, 0.3);
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        assert!((mixer.share[0] - 0.5).abs() < 0.01 && (mixer.share[1] - 0.5).abs() < 0.01);
        assert!((20.0 * mixer.gain[0].log10() + 6.02).abs() < 0.1, "each −6 dB (their sum unity)");
        assert!((mixer.open_microphones(&[0; INPUTS], 0) - 2.0).abs() < 0.05, "NOM 2");
        assert_eq!(mixer.share[5], 0.0, "an input not coming in has no share");
    }

    /// Checks that an input with more WEIGHT gets more of the mix.
    #[test]
    fn weight_favours_an_input() {
        let mut mixer = AutoMix::default();
        let sample_count = 9600;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        inputs[0] = tone(sample_count, 0.3);
        inputs[1] = tone(sample_count, 0.3);
        let mut weights = UNITY_WEIGHTS;
        weights[0] = decibels_to_gain(6.0); // HOST +6 decibels
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &weights, &NO_FOCUS, &AUTO, true, &mut out);
        assert!(mixer.share[0] > 0.6 && mixer.share[1] < 0.4, "the weighted one gets more: {:?}", &mixer.share[..2]);
    }

    /// Checks that in silence, "LAST MIC HOLD" keeps the last talker, and HOLD off shares evenly.
    #[test]
    fn silence_holds_or_shares_evenly() {
        let sample_count = 9600;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| tone(sample_count, 0.0)).collect();
        inputs[3] = tone(sample_count, 0.5);
        let mut out = vec![0.0; sample_count];
        let mut held = AutoMix::default();
        mono(&mut held, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        inputs = (0..INPUTS).map(|_| tone(48000, 0.0)).collect();
        out = vec![0.0; 48000];
        let mut even = held.clone();
        mono(&mut held, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        assert!(held.share[3] > 0.99, "LAST MIC HOLD: the last talker keeps it");
        mono(&mut even, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, false, &mut out);
        assert!(even.share.iter().all(|share| (share - 1.0 / 8.0).abs() < 1e-9), "HOLD off: even shares");
    }

    /// Checks that MAN goes through at unity, and that OFF is silent.
    #[test]
    fn manual_and_off() {
        let mut mixer = AutoMix::default();
        let sample_count = 4800;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        inputs[0] = vec![0.5; sample_count];
        inputs[1] = vec![0.25; sample_count];
        let mut mode = AUTO;
        mode[0] = Mode::Man;
        mode[1] = Mode::Off;
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &mode, true, &mut out);
        assert!((out[sample_count - 1] - 0.5).abs() < 1e-6, "MAN at unity, OFF silent: {}", out[sample_count - 1]);
        assert_eq!(mixer.open_microphones(&[0; INPUTS], 0), 0.0, "no AUTO input open");
    }

    /// Checks that a voice lights DIALOG and a steady hum does not, and that FOCUS lets the voice take the mix.
    #[test]
    fn dialog_and_focus() {
        let sample_rate = RATE as f64;
        let sine = |hertz: f64, amplitude: f64, sample_count: usize| -> Vec<f64> { (0..sample_count).map(|sample_index| amplitude * (2.0 * std::f64::consts::PI * hertz * sample_index as f64 / sample_rate).sin()).collect() };
        let mut mixer = AutoMix::default();
        let mut flat = AutoMix::default();
        // Ten seconds: HOST is quiet (a faint room). GUEST 1 is a steady 50 hertz hum that the floor learns.
        let sample_count = 480000;
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        inputs[0] = sine(1000.0, 0.0003, sample_count);
        inputs[1] = sine(50.0, 0.3, sample_count);
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &UNITY_WEIGHTS, &[1.0; INPUTS], &AUTO, true, &mut out);
        mono(&mut flat, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        assert!(!mixer.dialog(0) && !mixer.dialog(1), "nobody talking; the hum learned");
        // Then HOST talks (1 kilohertz, as loud as the hum).
        let sample_count = 24000;
        inputs[0] = sine(1000.0, 0.3, sample_count);
        inputs[1] = sine(50.0, 0.3, sample_count);
        let mut out = vec![0.0; sample_count];
        mono(&mut mixer, &inputs, &UNITY_WEIGHTS, &[1.0; INPUTS], &AUTO, true, &mut out);
        mono(&mut flat, &inputs, &UNITY_WEIGHTS, &NO_FOCUS, &AUTO, true, &mut out);
        assert!(mixer.dialog(0), "the voice lights DIALOG");
        assert!(!mixer.dialog(1), "a steady hum does not");
        assert!(mixer.share[0] > 0.9, "FOCUS full: the voice wins over an equally loud hum: {}", mixer.share[0]);
        assert!(flat.share[1] > 0.3, "FOCUS off: the hum takes its share: {}", flat.share[1]);
    }

    /// Checks the groups (one budget each), the bus assigns, and the dip and the return of the ducker.
    #[test]
    fn groups_buses_and_the_ducker() {
        let sample_count = 24000;
        let sample_rate = RATE as f64;
        let sine = |hertz: f64, amplitude: f64| -> Vec<f64> { (0..sample_count).map(|sample_index| amplitude * (2.0 * std::f64::consts::PI * hertz * sample_index as f64 / sample_rate).sin()).collect() };
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        inputs[0] = sine(1000.0, 0.3); // HOST, group A, talking
        inputs[2] = sine(700.0, 0.3); // GUEST 1, group B, talking
        inputs[3] = sine(500.0, 0.001); // GUEST 2, group B, quiet
        inputs[7] = sine(300.0, 0.2); // REMOTE 2: music, the ducker
        let mut setup = Setup { group: [0, 0, 1, 1, 0, 0, 0, DUCKER], ..Setup::default() };
        setup.duck_decibels[7] = -20.0;
        setup.assign[2] = [false, true, false, false];
        setup.assign[3] = [false, true, false, false];
        setup.assign[7] = [true, false, false, true];
        let mut mixer = AutoMix::default();
        let mut buses = vec![vec![0.0; sample_count]; BUSES];
        mixer.mix(&inputs, &setup, true, &mut buses);
        assert!(mixer.share[0] > 0.99, "HOST alone in A has all of A: {}", mixer.share[0]);
        assert!(mixer.share[2] > 0.99, "GUEST 1 has all of B, beside A: {}", mixer.share[2]);
        assert!((mixer.open_microphones(&setup.group, 0) - 1.0).abs() < 0.05 && (mixer.open_microphones(&setup.group, 1) - 1.0).abs() < 0.05, "each group its own one-mic budget");
        assert_eq!(mixer.share[7], 0.0, "the ducker takes no share");
        assert!((20.0 * mixer.duck[7].log10() + 20.0).abs() < 0.5, "talking dips the ducker 20 dB: {}", 20.0 * mixer.duck[7].log10());
        assert!(buses[2].iter().all(|sample| *sample == 0.0), "nothing on BUS 3");
        let energy = |bus: &Vec<f64>| bus[sample_count - 4800..].iter().map(|sample| sample * sample).sum::<f64>();
        assert!(energy(&buses[1]) > 0.0 && energy(&buses[3]) > 0.0, "GUEST 1 on BUS 2, the ducker on BUS 4");
        // All talkers stop: the ducker comes back up after its hold.
        let quiet: Vec<Vec<f64>> = inputs.iter().enumerate().map(|(input_index, input)| if input_index == 7 { sine(300.0, 0.2) } else if input.is_empty() { Vec::new() } else { vec![0.0; sample_count] }).collect();
        for _ in 0..16 {
            mixer.mix(&quiet, &setup, true, &mut buses);
        }
        assert!(mixer.duck[7] > 0.9, "back up after the hold: {}", mixer.duck[7]);
    }
    /// GATED (XTM (Ward-Beck XTM console) issue 132), known answers: one talker open at unity and a quiet microphone at
    /// OFF ATTENUATION (−15 decibels); two talkers open at −3.01 decibels each (NOM 2: −10·log10 2); silence after leaves
    /// the last microphone opened at unity ("LAST MIC ON", NOM 1) and the others at −15 decibels; with HOLD off every
    /// microphone goes to −15 decibels.
    #[test]
    fn gated_opens_talkers_with_open_microphone_attenuation_and_leaves_the_last_microphone_on() {
        let sample_rate = RATE as f64;
        let sine = |hertz: f64, amplitude: f64, sample_count: usize| -> Vec<f64> { (0..sample_count).map(|sample_index| amplitude * (2.0 * std::f64::consts::PI * hertz * sample_index as f64 / sample_rate).sin()).collect() };
        let setup = Setup { gated: [true, false, false], ..Setup::default() };
        let to_decibels = |gain: f64| 20.0 * gain.log10();
        let run = |mixer: &mut AutoMix, inputs: &[Vec<f64>], hold: bool| {
            let sample_count = inputs.iter().map(Vec::len).max().unwrap_or(0);
            let mut buses = vec![vec![0.0; sample_count]; BUSES];
            mixer.mix(inputs, &setup, hold, &mut buses);
        };
        let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        // HOST talks, SIDEKICK is a quiet open microphone (digital silence: no voice over its floor).
        inputs[0] = sine(1000.0, 0.3, 24000);
        inputs[1] = vec![0.0; 24000];
        let mut mixer = AutoMix::default();
        run(&mut mixer, &inputs, true);
        assert!(to_decibels(mixer.gain[0]).abs() < 0.01, "one talker: unity: {}", to_decibels(mixer.gain[0]));
        assert!((to_decibels(mixer.gain[1]) + 15.0).abs() < 0.01, "a closed mic at OFF ATTENUATION: {}", to_decibels(mixer.gain[1]));
        assert_eq!(mixer.open_microphones(&setup.group, 0), 1.0);
        // Both talk: each −3.01 decibels.
        inputs[1] = sine(700.0, 0.3, 24000);
        let mut mixer = AutoMix::default();
        run(&mut mixer, &inputs, true);
        assert!((to_decibels(mixer.gain[0]) + 3.0103).abs() < 0.01 && (to_decibels(mixer.gain[1]) + 3.0103).abs() < 0.01, "two open: −3 dB each: {} {}", to_decibels(mixer.gain[0]), to_decibels(mixer.gain[1]));
        assert_eq!(mixer.open_microphones(&setup.group, 0), 2.0, "NOM 2");
        // HOST stops first, SIDEKICK goes on: SIDEKICK is the last opened; then silence.
        inputs[0] = vec![0.0; 72000];
        inputs[1] = sine(700.0, 0.3, 72000);
        run(&mut mixer, &inputs, true);
        assert_eq!(mixer.last[0], Some(1), "HOST's gate closed after its hold: SIDEKICK is the last open");
        let quiet: Vec<Vec<f64>> = (0..INPUTS).map(|input_index| if input_index < 2 { vec![0.0; 96000] } else { Vec::new() }).collect();
        let mut off = mixer.clone();
        run(&mut mixer, &quiet, true);
        assert!(mixer.gate_position[1] < 0.01, "the gate itself has closed");
        assert!(to_decibels(mixer.gain[1]).abs() < 0.01, "LAST MIC ON: SIDEKICK stays at unity: {}", to_decibels(mixer.gain[1]));
        assert!((to_decibels(mixer.gain[0]) + 15.0).abs() < 0.01, "HOST down at OFF ATTENUATION");
        assert_eq!(mixer.open_microphones(&setup.group, 0), 1.0);
        run(&mut off, &quiet, false);
        assert!((to_decibels(off.gain[1]) + 15.0).abs() < 0.01, "HOLD off: every mic closes: {}", to_decibels(off.gain[1]));
    }
}
