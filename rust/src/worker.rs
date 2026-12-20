// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The worker thread of the rack: it reads a block from each input, mixes it and writes the four bus flows.
//!
//! Why a separate file: the thread is one job, apart from the API (lib.rs) and the mixer (automix.rs). lib.rs starts
//! `worker` from `start`.

use crate::automix::decibels_to_gain;
use crate::{bus_flow, bus_label, out_gain, rack, Rack, Setup, BUSES, DUCKER, INPUTS, NAMES, RATE, REV, SENS_RANGE, WEIGHT_RANGE};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
use wbs_rackio::lead::Lead;
use wbs_rackio::pace::{loud_slice, Pace, MIXER_REST};
use wbs_rackio::{lock, peaks, Reader, MAX_BLOCK, MAX_CHANNELS, RING_S};

/// One input of the worker: its flow and the read position.
struct In {
    src: String,
    r: Option<Reader>,
    cursor: usize,
}

impl In {
    /// Makes an input for the flow `src`, not open yet.
    fn new(src: &str) -> In {
        In { src: src.to_string(), r: None, cursor: 0 }
    }
    /// Tells if the engine made this flow again. Then the reader holds the old flow and must let it go
    /// (see Faders.WBSps.ca In::replaced).
    ///
    /// Why: without this, the input reads a dead flow and stays silent.
    fn replaced(&self) -> bool {
        match &self.r {
            Some(Reader::Own(f)) => engine().flow(&self.src).is_none_or(|g| !Arc::ptr_eq(&g, f)),
            _ => false,
        }
    }
    /// Gives the number of new frames (max. MAX_BLOCK). When the reader is too far behind, it jumps ahead.
    ///
    /// Why: the worker reads only what came since the last block. A closed flow lets the reader go.
    fn avail(&mut self) -> usize {
        let Some(r) = &self.r else { return 0 };
        let Some(head) = r.head() else {
            self.r = None;
            return 0;
        };
        let len = r.len().max(1);
        let mut a = (head + len - self.cursor) % len;
        if a > MAX_BLOCK {
            self.cursor = (head + len - MAX_BLOCK) % len;
            a = MAX_BLOCK;
        }
        a
    }
    /// Lets all but the newest `n` frames go. Why: what waited in an input while it was not the clock is old audio.
    fn keep(&mut self, n: usize) {
        if let Some((h, len)) = self.r.as_ref().and_then(|r| r.head().map(|h| (h, r.len().max(1)))) {
            self.cursor = (h + len - n.min(len)) % len;
        }
    }
    /// Reads `n` frames of the first channel. Adds zeros when the input has fewer frames.
    ///
    /// Why: the mixer needs one block of the same length from each input.
    fn take(&mut self, n: usize) -> Vec<f64> {
        if self.replaced() {
            self.r = None;
            return Vec::new();
        }
        let a = self.avail().min(n);
        let Some(r) = &self.r else { return Vec::new() };
        let len = r.len().max(1);
        let c = r.read(self.cursor, a);
        self.cursor = (self.cursor + a) % len;
        let mut v: Vec<f64> = c.into_iter().next().unwrap_or_default().into_iter().map(f64::from).collect();
        v.resize(n, 0.0);
        v
    }
}

/// Makes the four bus flows (wbs-a566-bus1 … 4) once, and gives them.
///
/// Why: the router and the receivers need the bus flows before audio comes.
fn ensure_outs() -> Vec<Arc<MxlFlow>> {
    let mut r = lock(rack());
    if r.outs.len() == BUSES {
        return r.outs.clone();
    }
    let e = engine();
    r.outs = (0..BUSES)
        .map(|j| {
            let (id, label) = (bus_flow(j), bus_label(j));
            let f = Arc::new(MxlFlow::new(&e.shm_base_dir(), &e.domain_id(), &id, &label, RATE, 1, RATE as usize * RING_S, 256, "rack"));
            wbs_mxl::register_flow(f.clone());
            wbs_log::info("a566", &format!("writing {id} ({label})"));
            f
        })
        .collect();
    r.outs.clone()
}

/// Gives the frames to mix now (0: wait): an input that gives frames in real time is the clock, else the wall clock
/// (wbs_rackio lead.rs).
///
/// Why: the first open input was the clock. When it was fed by the A566's own output, the mixer waited for itself for good
/// (Ward-Beck-Audio-Tap#52).
fn frames(ins: &mut [In], lead: &mut Lead, now: Instant) -> usize {
    let avail: Vec<Option<usize>> = ins.iter_mut().map(|i| if i.r.is_some() { Some(i.avail()) } else { None }).collect();
    let was = lead.at();
    let n = lead.frames(&avail, MAX_BLOCK, now);
    if let Some(i) = lead.at().filter(|_| lead.at() != was) {
        ins[i].keep(n);
    }
    n
}

/// Runs the rack: opens the inputs, reads a block from each, mixes it and writes the four buses. It never returns.
///
/// Why: the mix must run all the time, also while no face shows it. An input that gives frames in real
/// time is the clock; without one, the wall clock is the clock (`frames`).
pub(crate) fn worker() {
    let mut rev = u64::MAX;
    let mut ins: Vec<In> = (0..INPUTS).map(|_| In::new("")).collect();
    let mut tries = Instant::now() - Duration::from_secs(10);
    let mut lead = Lead::new(RATE, Instant::now());
    // The pace: 2 ms (5 ms on the wall clock) while sound comes in or goes out, 20 ms once all was silent for 4 s
    // (Ward-Beck-Audio-Tap#38). Why: with nothing routed the automixer mixed silence 200 times a second.
    let mut pace = Pace::new(Instant::now(), Duration::from_millis(2), MIXER_REST);
    let mut go = [1.0; BUSES];
    let outs = ensure_outs();
    loop {
        let now_rev = REV.load(Ordering::Acquire);
        if now_rev != rev {
            rev = now_rev;
            pace.wake(Instant::now()); // a change by the user runs at the short pace at once
            let want: Vec<String> = lock(rack()).inputs.iter().map(|s| s.flow.clone()).collect();
            for (i, w) in ins.iter_mut().zip(&want) {
                if i.src != *w {
                    *i = In::new(w);
                }
            }
            tries = Instant::now() - Duration::from_secs(10);
            if want.iter().all(String::is_empty) {
                lock(rack()).error.clear();
            }
        }
        for i in ins.iter_mut() {
            if i.replaced() {
                *i = In::new(&i.src.clone());
                tries = Instant::now() - Duration::from_secs(10);
            }
        }
        if ins.iter().any(|i| !i.src.is_empty() && i.r.is_none()) && tries.elapsed() >= Duration::from_secs(1) {
            tries = Instant::now();
            let mut why: Vec<String> = Vec::new();
            for (k, i) in ins.iter_mut().enumerate() {
                if i.src.is_empty() || i.r.is_some() {
                    continue;
                }
                match Reader::open(&i.src) {
                    Some(rd) if (1..=MAX_CHANNELS).contains(&rd.channels()) => {
                        if rd.rate() != RATE {
                            why.push(format!("{}: {} Hz (the bucket runs at 48 kHz)", NAMES[k], rd.rate()));
                        }
                        i.cursor = rd.head().unwrap_or(0);
                        lock(rack()).inputs[k].label = rd.label();
                        i.r = Some(rd);
                    }
                    Some(rd) => why.push(format!("{}: {} channels (1 … {MAX_CHANNELS})", NAMES[k], rd.channels())),
                    None => why.push(format!("{}: {} not found", NAMES[k], i.src)),
                }
            }
            lock(rack()).error = why.join("; ");
        } else if ins.iter().all(|i| i.src.is_empty() || i.r.is_some()) {
            let mut r = lock(rack());
            if !r.error.is_empty() && !r.error.contains("Hz") {
                r.error.clear();
            }
        }
        let n = frames(&mut ins, &mut lead, Instant::now());
        if n == 0 {
            std::thread::sleep(if pace.resting(Instant::now()) { MIXER_REST } else { Duration::from_millis(5) });
            continue;
        }
        let raw: Vec<Vec<f64>> = ins.iter_mut().map(|i| if i.r.is_some() { i.take(n) } else { Vec::new() }).collect();
        let heard_in = raw.iter().any(|b| loud_slice(b));
        let mut mixed = vec![vec![0.0; n]; BUSES];
        {
            let mut r = lock(rack());
            let Rack { inputs, mix, hold, out_db, out_peak, gated, gate_off_db, .. } = &mut *r;
            // SENSITIVITY, ramped across the block. The meter of each input reads after it.
            let x: Vec<Vec<f64>> = raw
                .into_iter()
                .zip(inputs.iter_mut())
                .map(|(b, s)| {
                    if b.is_empty() {
                        s.peak.clear();
                        return b;
                    }
                    let (g0, g1) = (s.gs, decibels_to_gain(s.sens_db.clamp(SENS_RANGE[0], SENS_RANGE[1])));
                    s.gs = g1;
                    let v: Vec<f64> = b.iter().enumerate().map(|(i, v)| v * (g0 + (g1 - g0) * (i + 1) as f64 / n as f64)).collect();
                    peaks(&[v.iter().map(|y| *y as f32).collect()], &mut s.peak);
                    v
                })
                .collect();
            let su = Setup {
                weight: std::array::from_fn(|i| decibels_to_gain(inputs[i].weight_db.clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]))),
                focus: std::array::from_fn(|i| inputs[i].focus),
                mode: std::array::from_fn(|i| inputs[i].mode()),
                group: std::array::from_fn(|i| inputs[i].group.min(DUCKER)),
                duck_decibels: std::array::from_fn(|i| inputs[i].duck_db),
                assign: std::array::from_fn(|i| inputs[i].buses),
                gated: *gated,
                gate_off_decibels: *gate_off_db,
            };
            mix.mix(&x, &su, *hold, &mut mixed);
            // The OUTPUT of each bus, ramped across the block.
            for j in 0..BUSES {
                let g1 = out_gain(out_db[j]);
                for (i, v) in mixed[j].iter_mut().enumerate() {
                    *v *= go[j] + (g1 - go[j]) * (i + 1) as f64 / n as f64;
                }
                go[j] = g1;
                peaks(&[mixed[j].iter().map(|y| *y as f32).collect()], &mut out_peak[j]);
            }
        }
        for (f, b) in outs.iter().zip(&mixed) {
            wbs_mxl::write_planar(f, std::slice::from_ref(b));
        }
        // On the wall clock (no input runs) a pass each 5 ms is enough.
        // Sound in or out keeps the short pace; at rest one pass each 20 ms.
        let wait = pace.after(heard_in || mixed.iter().any(|b| loud_slice(b)), Instant::now());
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
        let dir = std::env::temp_dir().join(format!("wbs-a566-loop-{}", std::process::id()));
        let flow = |id: &str| {
            let f = Arc::new(MxlFlow::new(&dir.to_string_lossy(), "dom", id, id, 48000, 1, 480_000, 256, "rack"));
            f.set_clock_locked(false);
            f.birth();
            f
        };
        let (out, src) = (flow("out"), flow("src"));
        let mut ins: Vec<In> = [&out, &src].iter().map(|f| In { src: f.flow_id.clone(), r: Some(Reader::Own((*f).clone())), cursor: 0 }).collect();
        let t0 = Instant::now();
        let mut lead = Lead::new(48000, t0);
        let mut all = 0;
        // 5 s in steps of 5 ms; the other input comes after the first second.
        for k in 1..=1000u64 {
            if k > 200 {
                wbs_mxl::write_planar(&src, &[vec![0.5; 240]]);
            }
            let n = frames(&mut ins, &mut lead, t0 + Duration::from_millis(5 * k));
            for i in ins.iter_mut() {
                let a = i.avail().min(n);
                i.cursor = (i.cursor + a) % 480_000;
            }
            if n > 0 {
                wbs_mxl::write_planar(&out, &[vec![0.0; n]]);
            }
            all += n;
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(all.abs_diff(5 * 48000) < 12_000, "{all} frames in 5 s");
    }
}
