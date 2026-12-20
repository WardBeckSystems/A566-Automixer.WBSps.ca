// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Golden files of the A566 automatic mixer (`AutoMix::mix`): fixed talkers and settings, test signals in, the
//! buses compared to the ones stored in `tests/golden/<case>.json` (XTM #24, "Test depth"). The measures and
//! tolerances are wbs-golden's.
//!
//! The gain sharing has a memory (the detectors, the shares, the ramps), so each run starts from a fresh mixer at
//! 48 kHz and goes in 256-frame blocks: the same warm-up every time.
//!
//! The cases (HOST carries the test signal; the others are steady tones in other bands):
//! - `two-talkers`: HOST and SIDEKICK (700 Hz, −20 dBFS) in group A, on BUS 1;
//! - `four-talkers`: HOST, SIDEKICK, GUEST 1 and GUEST 2 (700 Hz −20, 500 Hz −26, 1300 Hz −32 dBFS) in group A;
//! - `ducker`: HOST in A, REMOTE 2 (300 Hz, −10 dBFS) in X with a −20 dB dip, on BUS 1 and BUS 4;
//! - `hold-on`, `hold-off`: HOST and SIDEKICK with only a faint room (300 Hz, −90 dBFS), LAST MIC HOLD on and off.
//!   It shows in the silence after the impulse: HOLD keeps HOST open, HOLD off opens both at −6 dB.
//! - `gated-two-talkers`, `gated-last-mic`: the same two, group A GATED (XTM#132): two open gates at −3 dB each
//!   (NOM 2); with the faint room, LAST MIC ON keeps HOST open after the impulse, SIDEKICK at OFF ATTENUATION.
//!
//! A meant change of the sound: `WBS_GOLDEN_BLESS=1 cargo test -p wbs-a566 --test golden`, then commit the files.

use serde_json::{json, Value};
use std::path::PathBuf;
use wbs_a566::{AutoMix, Setup, BUSES, DUCKER, INPUTS};
use wbs_golden::{check, differs, impulse, impulse_report, in_blocks, staircase, tone};

/// One case: its setup, LAST MIC HOLD, the steady inputs beside HOST (input, Hz, dBFS) and
/// the buses it measures (0-based).
struct Case {
    name: &'static str,
    setup: Setup,
    hold: bool,
    others: Vec<(usize, f64, f64)>,
    buses: Vec<usize>,
}

/// Gives the cases. Why: one list for the files and the checks.
fn cases() -> Vec<Case> {
    let mut ducker = Setup::default();
    ducker.group[7] = DUCKER;
    ducker.duck_decibels[7] = -20.0;
    ducker.assign[7] = [true, false, false, true];
    let gated = Setup { gated: [true, false, false], ..Setup::default() };
    vec![
        Case { name: "gated-two-talkers", setup: gated.clone(), hold: true, others: vec![(1, 700.0, -20.0)], buses: vec![0] },
        Case { name: "gated-last-mic", setup: gated, hold: true, others: vec![(1, 300.0, -90.0)], buses: vec![0] },
        Case { name: "two-talkers", setup: Setup::default(), hold: true, others: vec![(1, 700.0, -20.0)], buses: vec![0] },
        Case { name: "four-talkers", setup: Setup::default(), hold: true, others: vec![(1, 700.0, -20.0), (2, 500.0, -26.0), (3, 1300.0, -32.0)], buses: vec![0] },
        Case { name: "ducker", setup: ducker, hold: true, others: vec![(7, 300.0, -10.0)], buses: vec![0, 3] },
        Case { name: "hold-on", setup: Setup::default(), hold: true, others: vec![(1, 300.0, -90.0)], buses: vec![0] },
        Case { name: "hold-off", setup: Setup::default(), hold: false, others: vec![(1, 300.0, -90.0)], buses: vec![0] },
    ]
}

/// Runs a fresh mixer on one case with `x` on HOST, in 256-frame blocks, and gives the measured buses.
fn run(c: &Case, x: &[f64]) -> Vec<Vec<f64>> {
    let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
    inputs[0] = x.to_vec();
    for &(i, hz, db) in &c.others {
        inputs[i] = tone(x.len(), hz, db);
    }
    let mut m = AutoMix::default();
    let mut out = vec![Vec::with_capacity(x.len()); c.buses.len()];
    in_blocks(x.len(), |a, b| {
        let blk: Vec<Vec<f64>> = inputs.iter().map(|v| if v.is_empty() { Vec::new() } else { v[a..b].to_vec() }).collect();
        let mut buses = vec![vec![0.0; b - a]; BUSES];
        m.mix(&blk, &c.setup, c.hold, &mut buses);
        for (o, &j) in out.iter_mut().zip(&c.buses) {
            o.extend(&buses[j]);
        }
    });
    out
}

/// Gives the report of one case: its impulse response and its steps on each measured bus.
fn report(c: &Case) -> Value {
    let names: Vec<String> = c.buses.iter().map(|j| format!("BUS {}", j + 1)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    json!({"impulse": impulse_report(&run(c, &impulse()), &names), "steps": wbs_golden::steps_report(&run(c, &staircase()))})
}

/// Checks each case against its golden file.
#[test]
fn every_setup_matches_its_golden_file() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut failures = Vec::new();
    for c in cases() {
        failures.extend(check(&dir, c.name, &report(&c), &report(&c), "wbs-a566"));
    }
    assert!(failures.is_empty(), "golden files:\n  {}", failures.join("\n  "));
}

/// Checks that LAST MIC HOLD changes the sound (else `hold-on` and `hold-off` test one thing twice).
#[test]
fn hold_changes_the_sound() {
    let c = cases();
    let on = c.iter().find(|c| c.name == "hold-on").map(report);
    let off = c.iter().find(|c| c.name == "hold-off").map(report);
    assert!(differs(&on.unwrap_or_default(), &off.unwrap_or_default()));
}
