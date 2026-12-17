// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The automatic mixer: gain sharing (Dugan) or GATED, DIALOG, FOCUS, the ducker and the bus assigns, one block at a time.
//!
//! GATED (per group, XTM.WBSps.ca#132, the DSP audit of 2026-12-13: "panels and press conferences where mics should
//! open and close clearly, last mic left on, NOM attenuation"): in place of the shares, each AUTO input of the group
//! has a gate.
//! - THRESHOLD: the voice band 9 dB over the input's own adaptive noise floor (the DIALOG detector). The gate's
//!   detector holds that ratio (up to 20 dB over the threshold) for HOLD (0.5 s), then lets it fall (RELEASE
//!   0.1 s: closed about 0.46 s after the hold).
//! - The gate curve is the M467's soft S-curve: p = 1 / (1 + e^(−0.75·(dB over the threshold))). The gain goes
//!   from OFF ATTENUATION (−15 dB by default, −80 … 0) at p = 0 to unity at p = 1.
//! - NOM attenuation: every gain of the group × 1/√NOM, NOM being the number of open gates. That is
//!   −10·log10(NOM) dB: two talkers open, each −3 dB, and the sum stays at the level of one open mic.
//! - LAST MIC ON (with LAST MIC HOLD): when every gate of the group has closed, the last one opened stays open.
//!
//! Why a separate file: the mixer is pure signal processing, without the API, the threads or the files. The tests can
//! run it on test signals. worker.rs calls `AutoMix::mix` for each block; lib.rs reads the shares, the gains and NOM.

use crate::{BUSES, DUCKER, DUCK_RANGE, INPUTS, OUT_RANGE, RATE};

/// The time that the ducker stays down after the last talker stops, in seconds.
const DUCK_HOLD_S: f64 = 2.0;
/// The time that the ducker takes to go down, in seconds.
const DUCK_ATT_S: f64 = 0.05;
/// The time that the ducker takes to come back up, in seconds.
const DUCK_REL_S: f64 = 1.0;
/// The time constant of the voice band power detector (for DIALOG), in seconds.
const DETECT_S: f64 = 0.02;
/// The attack of the side chain level detector (rectified), in seconds.
const LEVEL_ATT_S: f64 = 0.005;
/// The release of the side chain level detector, in seconds.
const LEVEL_REL_S: f64 = 0.1;
/// The ε in the divider of the gain sharing. Why: it prevents a division by zero.
const EPS: f64 = 1e-9;
/// The time constant of the gain ramp, in seconds. Why: a ramp prevents zipper noise.
const RAMP_S: f64 = 0.002;
/// The mean level below which the room is silent (−80 dBFS). Then the gains hold, or they share out evenly.
const SILENCE: f64 = 1e-4;
/// DIALOG: the voice band must be this much above the noise floor (power ratio, 9 dB).
const DIALOG_OVER: f64 = 7.943;
/// DIALOG: the voice band must be above this power (approx. −70 dBFS).
const DIALOG_MIN: f64 = 1e-7;
/// The time that DIALOG stays lit after the voice stops, in seconds.
const DIALOG_HOLD_S: f64 = 0.25;
/// The rate at which the noise floor goes up, in dB per second. The floor goes down at once.
const FLOOR_RISE_DB_S: f64 = 10.0;
/// The minimum noise floor (−90 dBFS). Why: from this floor, the detector learns a steady sound in a few seconds.
const FLOOR_MIN: f64 = 1e-9;
/// The voice band (high-pass, low-pass), Hz.
const VOICE_HZ: [f64; 2] = [200.0, 4000.0];
/// GATED: the threshold, dB of voice band over the input's noise floor. Why: the same 9 dB as DIALOG.
const GATE_OVER_DB: f64 = 9.0;
/// GATED: the hold of the gate's detector after the voice falls under the threshold, s. Why: a gate must not chatter
/// between words.
const GATE_HOLD_S: f64 = 0.5;
/// GATED: the release of the gate's detector after the hold (time constant), s. From its ceiling it closes in
/// about 0.46 s.
const GATE_REL_S: f64 = 0.1;
/// GATED: the ceiling of the gate's detector, dB over the threshold. Why: a loud talker must not hold the gate
/// open for seconds of release; 20 dB over, the curve is fully open (1 − 3·10⁻⁷).
const GATE_CEIL_DB: f64 = 20.0;
/// GATED: the attack of the gate's detector, s (the M467's 1 ms).
const GATE_ATT_S: f64 = 0.001;
/// GATED: the slope of the M467's S-curve, per dB over the threshold. Why: the same curve as the M467 gate.
const GATE_CURVE: f64 = 0.75;
/// GATED: OFF ATTENUATION, dB (min., max.). Why: a closed mic is down, not out (the room stays).
pub const GATE_OFF_RANGE: [f64; 2] = [-80.0, 0.0];
/// GATED: the OFF ATTENUATION at the start, dB.
pub const GATE_OFF_DB: f64 = -15.0;

/// A second-order filter section (RBJ cookbook), direct form I.
///
/// Why: the side chain uses a high-pass and a low-pass section to find the voice band for DIALOG and FOCUS.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    /// Makes a Butterworth high-pass (`hp`) or low-pass section at `hz`. Why: `AutoMix::new` makes the voice band.
    fn rbj(hp: bool, hz: f64, rate: f64) -> Biquad {
        let w = 2.0 * std::f64::consts::PI * hz / rate;
        let (c, al) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        let a0 = 1.0 + al;
        let b = if hp { [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0] } else { [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0] };
        Biquad { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [-2.0 * c / a0, (1.0 - al) / a0], ..Default::default() }
    }
    /// Filters one sample. Why: the side chain filters each sample of each input.
    fn run(&mut self, v: f64) -> f64 {
        let y = self.b[0] * v + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [v, self.x[0]];
        self.y = [y, self.y[0]];
        y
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
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Mode::Auto),
            "man" | "manual" => Some(Mode::Man),
            "off" => Some(Mode::Off),
            _ => None,
        }
    }
    /// Gives the mode as text. Why: the reverse of `parse`, for callers that show the mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Man => "man",
            Mode::Off => "off",
        }
    }
}

/// Gives the amplitude of `db` decibels. Why: the trims, the weights and the dips are set in dB.
pub(crate) fn db_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}
/// Gives the gain of a bus OUTPUT of `db` decibels. The bottom of the range (−80 dB) is off (0).
///
/// Why: the worker sets the level of each bus with it, and OFF must be silence.
pub fn out_gain(db: f64) -> f64 {
    if db <= OUT_RANGE[0] { 0.0 } else { db_gain(db.min(OUT_RANGE[1])) }
}

/// The state of the automatic mixer: what the detector of each input found, and the last shares.
///
/// Why: the detectors and the gains must continue from one block to the next. The worker keeps one `AutoMix`.
#[derive(Clone)]
pub struct AutoMix {
    /// The level Lᵢ of each input, followed (what the automixer hears: FOCUS sets the mix of the whole band and the
    /// voice band).
    pub env: [f64; INPUTS],
    lv_att: f64,
    lv_rel: f64,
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
    det: f64,
    ramp: f64,
    rise: f64,
    hang_n: usize,
    duck_n: usize,
    duck_att: f64,
    duck_rel: f64,
    /// GATED: the held voice-over-floor ratio of each input (power).
    pub gate: [f64; INPUTS],
    /// GATED: the samples left in each gate's hold.
    gate_held: [usize; INPUTS],
    /// GATED: the position of each gate on the M467 curve, 0 (closed) … 1 (open).
    pub gate_p: [f64; INPUTS],
    /// GATED: the last input opened in each group (LAST MIC ON).
    pub last: [Option<usize>; DUCKER],
    /// GATED: which groups were gated at the last block, and their open gates (NOM).
    gated: [bool; DUCKER],
    open_n: [usize; DUCKER],
    gate_att: f64,
    gate_rel: f64,
    gate_hold_n: usize,
}

/// The settings of each input that the automixer uses.
///
/// Why: the worker makes it from the state of the rack for each block. Then the mixer needs no lock.
#[derive(Clone)]
pub struct Setup {
    /// WEIGHT as an amplitude.
    pub w: [f64; INPUTS],
    /// FOCUS, 0 (the whole band) … 1 (only the voice band).
    pub focus: [f64; INPUTS],
    /// AUTO, MAN or OFF.
    pub mode: [Mode; INPUTS],
    /// 0 … 2 = A … C, 3 = X (DUCKER).
    pub group: [usize; INPUTS],
    /// DUCK, dB: how far an input of group X goes down.
    pub duck_db: [f64; INPUTS],
    /// The buses that each input is on, BUS 1 … 4.
    pub assign: [[bool; BUSES]; INPUTS],
    /// GATED (true) or gain SHARING (false), for each group A … C.
    pub gated: [bool; DUCKER],
    /// GATED: OFF ATTENUATION, dB.
    pub gate_off_db: f64,
}

/// Each input: weight 0 dB, FOCUS 50 %, AUTO, group A, DUCK −15 dB, on BUS 1. Why: the tests start from it.
impl Default for Setup {
    fn default() -> Setup {
        Setup { w: [1.0; INPUTS], focus: [0.5; INPUTS], mode: [Mode::Auto; INPUTS], group: [0; INPUTS], duck_db: [-15.0; INPUTS], assign: [[true, false, false, false]; INPUTS], gated: [false; DUCKER], gate_off_db: GATE_OFF_DB }
    }
}

/// A mixer at 48 kHz. Why: the rack runs at `RATE`.
impl Default for AutoMix {
    fn default() -> AutoMix {
        AutoMix::new(RATE)
    }
}

impl AutoMix {
    /// Makes a mixer for `rate` Hz: it works out each time constant for that rate. Why: the coefficients depend on the rate.
    pub fn new(rate: u32) -> AutoMix {
        let r = rate as f64;
        let band = [Biquad::rbj(true, VOICE_HZ[0], r), Biquad::rbj(false, VOICE_HZ[1], r)];
        AutoMix {
            env: [0.0; INPUTS],
            voice: [0.0; INPUTS],
            floor: [1.0; INPUTS],
            hang: [0; INPUTS],
            band: [band; INPUTS],
            share: [0.0; INPUTS],
            gain: [0.0; INPUTS],
            duck: [1.0; INPUTS],
            duck_hang: 0,
            lv_att: 1.0 - (-1.0 / (LEVEL_ATT_S * r)).exp(),
            lv_rel: 1.0 - (-1.0 / (LEVEL_REL_S * r)).exp(),
            duck_n: (DUCK_HOLD_S * r) as usize,
            duck_att: 1.0 - (-1.0 / (DUCK_ATT_S * r)).exp(),
            duck_rel: 1.0 - (-1.0 / (DUCK_REL_S * r)).exp(),
            det: 1.0 - (-1.0 / (DETECT_S * r)).exp(),
            ramp: 1.0 - (-1.0 / (RAMP_S * r)).exp(),
            rise: 10f64.powf(FLOOR_RISE_DB_S / 10.0 / r),
            hang_n: (DIALOG_HOLD_S * r) as usize,
            gate: [0.0; INPUTS],
            gate_held: [0; INPUTS],
            gate_p: [0.0; INPUTS],
            last: [None; DUCKER],
            gated: [false; DUCKER],
            open_n: [0; DUCKER],
            gate_att: 1.0 - (-1.0 / (GATE_ATT_S * r)).exp(),
            gate_rel: (-1.0 / (GATE_REL_S * r)).exp(),
            gate_hold_n: (GATE_HOLD_S * r) as usize,
        }
    }

    /// Calculates the shares for this moment. `w`: the weight of each input (amplitude). `open`: audio comes in on the
    /// input.
    ///
    /// Why: each group of AUTO inputs shares one open microphone. Other inputs get no share.
    pub fn shares(&mut self, w: &[f64; INPUTS], mode: &[Mode; INPUTS], group: &[usize; INPUTS], open: &[bool; INPUTS], hold: bool) {
        self.gates(&Setup { w: *w, mode: *mode, group: *group, ..Setup::default() }, open, hold);
    }

    /// Calculates the target gain of each AUTO input: its share (SHARING groups) or its gate (GATED groups).
    ///
    /// Why: `mix` calls it each 16 samples with the whole setup; `shares` is the SHARING-only entry of the tests.
    fn gates(&mut self, su: &Setup, open: &[bool; INPUTS], hold: bool) {
        let (w, mode, group) = (&su.w, &su.mode, &su.group);
        let mut s = self.share;
        self.gated = su.gated;
        for g in 0..DUCKER {
            let auto: Vec<usize> = (0..INPUTS).filter(|&i| group[i] == g && mode[i] == Mode::Auto && open[i]).collect();
            if su.gated[g] {
                self.gated_shares(g, &auto, su.gate_off_db, hold, &mut s);
            } else {
                self.group_shares(&auto, w, hold, &mut s);
            }
        }
        for i in 0..INPUTS {
            if group[i] >= DUCKER || mode[i] != Mode::Auto || !open[i] {
                s[i] = 0.0;
            }
        }
        self.share = s;
    }

    /// Calculates the shares of one group into `s`. `auto`: the AUTO inputs of the group that have audio.
    ///
    /// Why: each group has its own budget of one open microphone. In silence, LAST MIC HOLD keeps the shares.
    fn group_shares(&self, auto: &[usize], w: &[f64; INPUTS], hold: bool, s: &mut [f64; INPUTS]) {
        let total: f64 = auto.iter().map(|&i| w[i] * self.env[i]).sum();
        let n = auto.len();
        if n == 0 {
            return;
        }
        // The mean level of the AUTO inputs (without weights) tells if a person talks.
        let mean = auto.iter().map(|&i| self.env[i]).sum::<f64>() / n as f64;
        if mean < SILENCE || total <= 0.0 {
            let held: f64 = auto.iter().map(|&i| self.share[i]).sum();
            if hold && held > 0.5 {
                // The last talker keeps the share. The shares are normalised again: an input that left gives its share back.
                for &i in auto {
                    s[i] = self.share[i] / held;
                }
            } else {
                for &i in auto {
                    s[i] = 1.0 / n as f64;
                }
            }
        } else {
            for &i in auto {
                s[i] = w[i] * self.env[i] / (EPS + total);
            }
        }
    }

    /// Calculates the gains of one GATED group `g` into `s`: each gate on the M467 curve between OFF ATTENUATION and
    /// unity, LAST MIC ON, all × 1/√NOM.
    ///
    /// Why: a gated automixer opens and closes mics clearly; NOM keeps the sum at the level of one open mic.
    fn gated_shares(&mut self, g: usize, auto: &[usize], off_db: f64, hold: bool, s: &mut [f64; INPUTS]) {
        let off = db_gain(off_db.clamp(GATE_OFF_RANGE[0], GATE_OFF_RANGE[1]));
        let open: Vec<usize> = auto.iter().copied().filter(|&i| self.gate_p[i] > 0.5).collect();
        if let Some(&loudest) = open.iter().max_by(|&&a, &&b| self.gate[a].total_cmp(&self.gate[b])) {
            if self.last[g].is_none_or(|l| !open.contains(&l)) {
                self.last[g] = Some(loudest);
            }
        }
        // LAST MIC ON: nobody open, the last one opened (still an AUTO input of the group) stays fully open.
        let keep = if open.is_empty() && hold { self.last[g].filter(|l| auto.contains(l)) } else { None };
        let nom = (open.len() + keep.is_some() as usize).max(1);
        self.open_n[g] = open.len() + keep.is_some() as usize;
        let k = 1.0 / (nom as f64).sqrt();
        for &i in auto {
            let p = if Some(i) == keep { 1.0 } else { self.gate_p[i] };
            s[i] = (off + (1.0 - off) * p) * k;
        }
    }

    /// Tells if a person talks into input `i` now (DIALOG). Why: the lamp, the devices and the ducker use it.
    pub fn dialog(&self, i: usize) -> bool {
        self.hang[i] > 0
    }

    /// Mixes one block onto the buses `out` (each bus as long as the block). `x[i]`: input `i` after SENSITIVITY
    /// (empty: no audio).
    ///
    /// Why: this is the program path and the side chain of the rack. The shares are calculated each 16 samples,
    /// because the detector is slower than that.
    pub fn mix(&mut self, x: &[Vec<f64>], su: &Setup, hold: bool, out: &mut [Vec<f64>]) {
        let open: [bool; INPUTS] = std::array::from_fn(|i| x.get(i).is_some_and(|v| !v.is_empty()));
        let (focus, mode) = (&su.focus, &su.mode);
        let n = out.first().map_or(0, Vec::len);
        let duck_to: [f64; INPUTS] = std::array::from_fn(|i| db_gain(su.duck_db[i].clamp(DUCK_RANGE[0], DUCK_RANGE[1])));
        for t in 0..n {
            for i in 0..INPUTS {
                if open[i] {
                    let v = x[i][t];
                    let hp = self.band[i][0].run(v);
                    let vb = self.band[i][1].run(hp);
                    self.voice[i] += (vb * vb - self.voice[i]) * self.det;
                    let f = focus[i].clamp(0.0, 1.0);
                    let d = v + (vb - v) * f;
                    let a = d.abs();
                    self.env[i] += (a - self.env[i]) * if a > self.env[i] { self.lv_att } else { self.lv_rel };
                    // The noise floor goes down at once and up slowly.
                    self.floor[i] = if self.voice[i] < self.floor[i] { self.voice[i].max(FLOOR_MIN) } else { self.floor[i] * self.rise };
                    if self.voice[i] > DIALOG_MIN && self.voice[i] > self.floor[i] * DIALOG_OVER {
                        self.hang[i] = self.hang_n;
                    } else if self.hang[i] > 0 {
                        self.hang[i] -= 1;
                    }
                    if su.group[i] < DUCKER && su.gated[su.group[i]] {
                        self.gate_detect(i);
                    }
                } else {
                    self.env[i] = 0.0;
                    self.voice[i] = 0.0;
                    self.hang[i] = 0;
                    self.gate[i] = 0.0;
                    self.gate_p[i] = 0.0;
                }
            }
            if t % 16 == 0 {
                self.gates(su, &open, hold);
            }
            // The DUCKER goes down while a person in A, B or C talks (and is not muted). It stays down DUCK_HOLD_S after.
            if (0..INPUTS).any(|i| su.group[i] < DUCKER && mode[i] != Mode::Off && self.hang[i] > 0) {
                self.duck_hang = self.duck_n;
            } else if self.duck_hang > 0 {
                self.duck_hang -= 1;
            }
            for o in out.iter_mut() {
                o[t] = 0.0;
            }
            for i in 0..INPUTS {
                let ducker = su.group[i] >= DUCKER;
                if ducker {
                    let to = if self.duck_hang > 0 { duck_to[i] } else { 1.0 };
                    self.duck[i] += (to - self.duck[i]) * if to < self.duck[i] { self.duck_att } else { self.duck_rel };
                } else {
                    self.duck[i] = 1.0;
                }
                let target = match mode[i] {
                    _ if !open[i] => 0.0,
                    Mode::Off => 0.0,
                    Mode::Man => 1.0,
                    Mode::Auto if ducker => self.duck[i],
                    Mode::Auto => self.share[i],
                };
                self.gain[i] += (target - self.gain[i]) * self.ramp;
                if open[i] {
                    let v = x[i][t] * self.gain[i];
                    for (j, o) in out.iter_mut().enumerate() {
                        if su.assign[i].get(j).copied().unwrap_or(false) {
                            o[t] += v;
                        }
                    }
                }
            }
        }
    }

    /// Runs the gate detector of input `i` for one sample: the voice-over-floor ratio with attack, HOLD and RELEASE,
    /// and its place on the M467 curve.
    ///
    /// Why: GATED groups open and close their mics on it.
    fn gate_detect(&mut self, i: usize) {
        let ceil = 10f64.powf((GATE_OVER_DB + GATE_CEIL_DB) / 10.0);
        let r = if self.voice[i] > DIALOG_MIN { (self.voice[i] / self.floor[i].max(FLOOR_MIN)).min(ceil) } else { 0.0 };
        if r > self.gate[i] {
            self.gate[i] += (r - self.gate[i]) * self.gate_att;
        } else if self.gate_held[i] > 0 {
            self.gate_held[i] -= 1;
        } else {
            self.gate[i] *= self.gate_rel;
        }
        if r >= DIALOG_OVER {
            self.gate_held[i] = self.gate_hold_n;
        }
        let over = if self.gate[i] > 1e-12 { 10.0 * self.gate[i].log10() - GATE_OVER_DB } else { -120.0 };
        self.gate_p[i] = 1.0 / (1.0 + (-GATE_CURVE * over).exp());
    }

    /// Gives NOM of group `g`: the number of open microphones that its mix is equal to, 1 / Σ share² (0 with no open
    /// AUTO input).
    ///
    /// Why: GET /api/a566 shows it for each group.
    pub fn nom(&self, group: &[usize; INPUTS], g: usize) -> f64 {
        if self.gated.get(g).copied().unwrap_or(false) {
            return self.open_n[g] as f64;
        }
        let q: f64 = (0..INPUTS).filter(|&i| group[i] == g).map(|i| self.share[i] * self.share[i]).sum();
        if q > 0.0 { 1.0 / q } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: [f64; INPUTS] = [1.0; INPUTS];
    const AUTO: [Mode; INPUTS] = [Mode::Auto; INPUTS];
    const F: [f64; INPUTS] = [0.0; INPUTS];

    /// Mixes with each input in group A on BUS 1, and gives BUS 1. Why: most tests need only one bus.
    fn mono(m: &mut AutoMix, x: &[Vec<f64>], w: &[f64; INPUTS], f: &[f64; INPUTS], mode: &[Mode; INPUTS], hold: bool, out: &mut Vec<f64>) {
        let su = Setup { w: *w, focus: *f, mode: *mode, ..Setup::default() };
        let mut b = vec![vec![0.0; out.len()]; BUSES];
        m.mix(x, &su, hold, &mut b);
        *out = b.swap_remove(0);
    }

    /// Gives `n` samples of a tone of amplitude `a`. Why: the tests need a test signal.
    fn tone(n: usize, a: f64) -> Vec<f64> {
        (0..n).map(|i| a * (i as f64 * 0.13).sin()).collect()
    }

    /// Checks that one talker gets nearly all of the mix, and that the shares add up to one (NOM 1).
    #[test]
    fn one_talker_takes_the_mix() {
        let mut m = AutoMix::default();
        let n = 9600;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| tone(n, 0.001)).collect(); // the room
        x[2] = tone(n, 0.5); // GUEST 1 talks
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &W, &F, &AUTO, true, &mut out);
        assert!(m.share[2] > 0.98, "the talker has nearly all of it: {}", m.share[2]);
        assert!((m.share.iter().sum::<f64>() - 1.0).abs() < 1e-6, "the shares add up to one");
        assert!(m.gain[2] > 0.98 && m.gain[0] < 0.05, "talker open, the rest down");
        assert!((m.nom(&[0; INPUTS], 0) - 1.0).abs() < 0.05, "NOM 1");
    }

    /// Checks that two equal talkers get −6 dB each (NOM 2), and that an input without audio has no share.
    #[test]
    fn two_talkers_share_evenly() {
        let mut m = AutoMix::default();
        let n = 9600;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        x[0] = tone(n, 0.3);
        x[1] = tone(n, 0.3);
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &W, &F, &AUTO, true, &mut out);
        assert!((m.share[0] - 0.5).abs() < 0.01 && (m.share[1] - 0.5).abs() < 0.01);
        assert!((20.0 * m.gain[0].log10() + 6.02).abs() < 0.1, "each −6 dB (their sum unity)");
        assert!((m.nom(&[0; INPUTS], 0) - 2.0).abs() < 0.05, "NOM 2");
        assert_eq!(m.share[5], 0.0, "an input not coming in has no share");
    }

    /// Checks that an input with more WEIGHT gets more of the mix.
    #[test]
    fn weight_favours_an_input() {
        let mut m = AutoMix::default();
        let n = 9600;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        x[0] = tone(n, 0.3);
        x[1] = tone(n, 0.3);
        let mut w = W;
        w[0] = db_gain(6.0); // HOST +6 dB
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &w, &F, &AUTO, true, &mut out);
        assert!(m.share[0] > 0.6 && m.share[1] < 0.4, "the weighted one gets more: {:?}", &m.share[..2]);
    }

    /// Checks that in silence, LAST MIC HOLD keeps the last talker, and HOLD off shares evenly.
    #[test]
    fn silence_holds_or_shares_evenly() {
        let n = 9600;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| tone(n, 0.0)).collect();
        x[3] = tone(n, 0.5);
        let mut out = vec![0.0; n];
        let mut held = AutoMix::default();
        mono(&mut held, &x, &W, &F, &AUTO, true, &mut out);
        x = (0..INPUTS).map(|_| tone(48000, 0.0)).collect();
        out = vec![0.0; 48000];
        let mut even = held.clone();
        mono(&mut held, &x, &W, &F, &AUTO, true, &mut out);
        assert!(held.share[3] > 0.99, "LAST MIC HOLD: the last talker keeps it");
        mono(&mut even, &x, &W, &F, &AUTO, false, &mut out);
        assert!(even.share.iter().all(|s| (s - 1.0 / 8.0).abs() < 1e-9), "HOLD off: even shares");
    }

    /// Checks that MAN goes through at unity, and that OFF is silent.
    #[test]
    fn manual_and_off() {
        let mut m = AutoMix::default();
        let n = 4800;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        x[0] = vec![0.5; n];
        x[1] = vec![0.25; n];
        let mut mode = AUTO;
        mode[0] = Mode::Man;
        mode[1] = Mode::Off;
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &W, &F, &mode, true, &mut out);
        assert!((out[n - 1] - 0.5).abs() < 1e-6, "MAN at unity, OFF silent: {}", out[n - 1]);
        assert_eq!(m.nom(&[0; INPUTS], 0), 0.0, "no AUTO input open");
    }

    /// Checks that a voice lights DIALOG and a steady hum does not, and that FOCUS makes the voice win.
    #[test]
    fn dialog_and_focus() {
        let r = RATE as f64;
        let sine = |hz: f64, a: f64, n: usize| -> Vec<f64> { (0..n).map(|i| a * (2.0 * std::f64::consts::PI * hz * i as f64 / r).sin()).collect() };
        let mut m = AutoMix::default();
        let mut flat = AutoMix::default();
        // Ten seconds: HOST is quiet (a faint room). GUEST 1 is a steady 50 Hz hum that the floor learns.
        let n = 480000;
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        x[0] = sine(1000.0, 0.0003, n);
        x[1] = sine(50.0, 0.3, n);
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &W, &[1.0; INPUTS], &AUTO, true, &mut out);
        mono(&mut flat, &x, &W, &F, &AUTO, true, &mut out);
        assert!(!m.dialog(0) && !m.dialog(1), "nobody talking; the hum learned");
        // Then HOST talks (1 kHz, as loud as the hum).
        let n = 24000;
        x[0] = sine(1000.0, 0.3, n);
        x[1] = sine(50.0, 0.3, n);
        let mut out = vec![0.0; n];
        mono(&mut m, &x, &W, &[1.0; INPUTS], &AUTO, true, &mut out);
        mono(&mut flat, &x, &W, &F, &AUTO, true, &mut out);
        assert!(m.dialog(0), "the voice lights DIALOG");
        assert!(!m.dialog(1), "a steady hum does not");
        assert!(m.share[0] > 0.9, "FOCUS full: the voice wins over an equally loud hum: {}", m.share[0]);
        assert!(flat.share[1] > 0.3, "FOCUS off: the hum takes its share: {}", flat.share[1]);
    }

    /// Checks the groups (one budget each), the bus assigns, and the dip and the return of the ducker.
    #[test]
    fn groups_buses_and_the_ducker() {
        let n = 24000;
        let r = RATE as f64;
        let sine = |hz: f64, a: f64| -> Vec<f64> { (0..n).map(|i| a * (2.0 * std::f64::consts::PI * hz * i as f64 / r).sin()).collect() };
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        x[0] = sine(1000.0, 0.3); // HOST, group A, talking
        x[2] = sine(700.0, 0.3); // GUEST 1, group B, talking
        x[3] = sine(500.0, 0.001); // GUEST 2, group B, quiet
        x[7] = sine(300.0, 0.2); // REMOTE 2: music, the ducker
        let mut su = Setup { group: [0, 0, 1, 1, 0, 0, 0, DUCKER], ..Setup::default() };
        su.duck_db[7] = -20.0;
        su.assign[2] = [false, true, false, false];
        su.assign[3] = [false, true, false, false];
        su.assign[7] = [true, false, false, true];
        let mut m = AutoMix::default();
        let mut b = vec![vec![0.0; n]; BUSES];
        m.mix(&x, &su, true, &mut b);
        assert!(m.share[0] > 0.99, "HOST alone in A has all of A: {}", m.share[0]);
        assert!(m.share[2] > 0.99, "GUEST 1 has all of B, beside A: {}", m.share[2]);
        assert!((m.nom(&su.group, 0) - 1.0).abs() < 0.05 && (m.nom(&su.group, 1) - 1.0).abs() < 0.05, "each group its own one-mic budget");
        assert_eq!(m.share[7], 0.0, "the ducker takes no share");
        assert!((20.0 * m.duck[7].log10() + 20.0).abs() < 0.5, "talking dips the ducker 20 dB: {}", 20.0 * m.duck[7].log10());
        assert!(b[2].iter().all(|v| *v == 0.0), "nothing on BUS 3");
        let e = |v: &Vec<f64>| v[n - 4800..].iter().map(|y| y * y).sum::<f64>();
        assert!(e(&b[1]) > 0.0 && e(&b[3]) > 0.0, "GUEST 1 on BUS 2, the ducker on BUS 4");
        // All talkers stop: the ducker comes back up after its hold.
        let quiet: Vec<Vec<f64>> = x.iter().enumerate().map(|(i, v)| if i == 7 { sine(300.0, 0.2) } else if v.is_empty() { Vec::new() } else { vec![0.0; n] }).collect();
        for _ in 0..16 {
            m.mix(&quiet, &su, true, &mut b);
        }
        assert!(m.duck[7] > 0.9, "back up after the hold: {}", m.duck[7]);
    }
    /// GATED (XTM#132), known answers: one talker open at unity and a quiet mic at OFF ATTENUATION (−15 dB); two
    /// talkers open at −3.01 dB each (NOM 2: −10·log10 2); silence after leaves the last mic opened at unity (LAST
    /// MIC ON, NOM 1) and the others at −15 dB; with HOLD off every mic goes to −15 dB.
    #[test]
    fn gated_opens_talkers_with_nom_attenuation_and_leaves_the_last_mic_on() {
        let r = RATE as f64;
        let sine = |hz: f64, a: f64, n: usize| -> Vec<f64> { (0..n).map(|i| a * (2.0 * std::f64::consts::PI * hz * i as f64 / r).sin()).collect() };
        let su = Setup { gated: [true, false, false], ..Setup::default() };
        let db = |g: f64| 20.0 * g.log10();
        let run = |m: &mut AutoMix, x: &[Vec<f64>], hold: bool| {
            let n = x.iter().map(Vec::len).max().unwrap_or(0);
            let mut b = vec![vec![0.0; n]; BUSES];
            m.mix(x, &su, hold, &mut b);
        };
        let mut x: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
        // HOST talks, SIDEKICK is a quiet open mic (digital silence: no voice over its floor).
        x[0] = sine(1000.0, 0.3, 24000);
        x[1] = vec![0.0; 24000];
        let mut m = AutoMix::default();
        run(&mut m, &x, true);
        assert!(db(m.gain[0]).abs() < 0.01, "one talker: unity: {}", db(m.gain[0]));
        assert!((db(m.gain[1]) + 15.0).abs() < 0.01, "a closed mic at OFF ATTENUATION: {}", db(m.gain[1]));
        assert_eq!(m.nom(&su.group, 0), 1.0);
        // Both talk: each −3.01 dB.
        x[1] = sine(700.0, 0.3, 24000);
        let mut m = AutoMix::default();
        run(&mut m, &x, true);
        assert!((db(m.gain[0]) + 3.0103).abs() < 0.01 && (db(m.gain[1]) + 3.0103).abs() < 0.01, "two open: −3 dB each: {} {}", db(m.gain[0]), db(m.gain[1]));
        assert_eq!(m.nom(&su.group, 0), 2.0, "NOM 2");
        // HOST stops first, SIDEKICK goes on: SIDEKICK is the last opened; then silence.
        x[0] = vec![0.0; 72000];
        x[1] = sine(700.0, 0.3, 72000);
        run(&mut m, &x, true);
        assert_eq!(m.last[0], Some(1), "HOST's gate closed after its hold: SIDEKICK is the last open");
        let quiet: Vec<Vec<f64>> = (0..INPUTS).map(|i| if i < 2 { vec![0.0; 96000] } else { Vec::new() }).collect();
        let mut off = m.clone();
        run(&mut m, &quiet, true);
        assert!(m.gate_p[1] < 0.01, "the gate itself has closed");
        assert!(db(m.gain[1]).abs() < 0.01, "LAST MIC ON: SIDEKICK stays at unity: {}", db(m.gain[1]));
        assert!((db(m.gain[0]) + 15.0).abs() < 0.01, "HOST down at OFF ATTENUATION");
        assert_eq!(m.nom(&su.group, 0), 1.0);
        run(&mut off, &quiet, false);
        assert!((db(off.gain[1]) + 15.0).abs() < 0.01, "HOLD off: every mic closes: {}", db(off.gain[1]));
    }
}
