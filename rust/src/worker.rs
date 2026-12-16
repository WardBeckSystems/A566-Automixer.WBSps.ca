// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The worker thread of the rack: it reads a block from each input, mixes it and writes the four bus flows.
//!
//! Why a separate file: the thread is one job, apart from the API (lib.rs) and the mixer (automix.rs). lib.rs starts
//! `worker` from `start`.

use crate::automix::db_gain;
use crate::{bus_flow, bus_label, out_gain, rack, Rack, Setup, BUSES, DUCKER, INPUTS, NAMES, RATE, REV, SENS_RANGE, WEIGHT_RANGE};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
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

/// Runs the rack: opens the inputs, reads a block from each, mixes it and writes the four buses. It never returns.
///
/// Why: the mix must run all the time, also while no face shows it. The first open input is the clock; without one,
/// the wall clock is the clock (silence out).
pub(crate) fn worker() {
    let mut rev = u64::MAX;
    let mut ins: Vec<In> = (0..INPUTS).map(|_| In::new("")).collect();
    let mut tries = Instant::now() - Duration::from_secs(10);
    let mut quiet = Instant::now();
    let mut go = [1.0; BUSES];
    let outs = ensure_outs();
    loop {
        let now_rev = REV.load(Ordering::Acquire);
        if now_rev != rev {
            rev = now_rev;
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
        // The clock is the first open input. Without one, the wall clock is the clock (silence out).
        let n = match ins.iter().position(|i| i.r.is_some()) {
            Some(lead) => {
                quiet = Instant::now();
                ins[lead].avail()
            }
            None => {
                let n = (RATE as f64 * quiet.elapsed().as_secs_f64()) as usize;
                if n > 0 {
                    quiet = Instant::now();
                }
                n.min(MAX_BLOCK)
            }
        };
        if n == 0 {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let raw: Vec<Vec<f64>> = ins.iter_mut().map(|i| if i.r.is_some() { i.take(n) } else { Vec::new() }).collect();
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
                    let (g0, g1) = (s.gs, db_gain(s.sens_db.clamp(SENS_RANGE[0], SENS_RANGE[1])));
                    s.gs = g1;
                    let v: Vec<f64> = b.iter().enumerate().map(|(i, v)| v * (g0 + (g1 - g0) * (i + 1) as f64 / n as f64)).collect();
                    peaks(&[v.iter().map(|y| *y as f32).collect()], &mut s.peak);
                    v
                })
                .collect();
            let su = Setup {
                w: std::array::from_fn(|i| db_gain(inputs[i].weight_db.clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]))),
                focus: std::array::from_fn(|i| inputs[i].focus),
                mode: std::array::from_fn(|i| inputs[i].mode()),
                group: std::array::from_fn(|i| inputs[i].group.min(DUCKER)),
                duck_db: std::array::from_fn(|i| inputs[i].duck_db),
                assign: std::array::from_fn(|i| inputs[i].buses),
                gated: *gated,
                gate_off_db: *gate_off_db,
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
        std::thread::sleep(Duration::from_millis(2));
    }
}
