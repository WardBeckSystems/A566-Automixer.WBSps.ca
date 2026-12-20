// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Golden files of the A566 automatic mixer (`AutoMix::mix`): fixed talkers and settings, test signals in, the
//! buses compared to the ones stored in `tests/golden/<case>.json` (XTM (Ward-Beck XTM console) #24, "Test depth"). The measures and
//! tolerances are wbs-golden's.
//!
//! The gain sharing has a memory (the detectors, the shares, the ramps), so each run starts from a fresh mixer at
//! 48 kHz and goes in 256-frame blocks: the same warm-up every time.
//!
//! The cases (HOST carries the test signal; the others are steady tones in other bands):
//! - `two-talkers`: HOST and SIDEKICK (700 hertz, −20 dBFS) in group A, on BUS 1;
//! - `four-talkers`: HOST, SIDEKICK, GUEST 1 and GUEST 2 (700 hertz −20, 500 hertz −26, 1300 hertz −32 dBFS) in group A;
//! - `ducker`: HOST in A, REMOTE 2 (300 hertz, −10 dBFS) in X with a −20 decibels dip, on BUS 1 and BUS 4;
//! - `hold-on`, `hold-off`: HOST and SIDEKICK with only a faint room (300 hertz, −90 dBFS), LAST MICROPHONE HOLD on and off.
//!   It shows in the silence after the impulse: HOLD keeps HOST open, HOLD off opens both at −6 decibels.
//! - `gated-two-talkers`, `gated-last-mic`: the same two, group A GATED (XTM#132): two open gates at −3 decibels each
//!   (NOM (Number of Open Microphones) 2); with the faint room, LAST MICROPHONE ON keeps HOST open after the impulse, SIDEKICK at OFF ATTENUATION.
//!
//! A meant change of the sound: `WBS_GOLDEN_BLESS=1 cargo test -p wbs-a566 --test golden`, then commit the files.

use serde_json::{json, Value};
use std::path::PathBuf;
use wbs_a566::{AutoMix, Setup, BUSES, DUCKER, INPUTS};
use wbs_golden::{check, differs, impulse, impulse_report, in_blocks, staircase, tone};

/// One case: its setup, LAST MICROPHONE HOLD, the steady inputs beside HOST (input, hertz, dBFS) and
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
fn run(case: &Case, host_input: &[f64]) -> Vec<Vec<f64>> {
    let mut inputs: Vec<Vec<f64>> = (0..INPUTS).map(|_| Vec::new()).collect();
    inputs[0] = host_input.to_vec();
    for &(input_index, frequency, level) in &case.others {
        inputs[input_index] = tone(host_input.len(), frequency, level);
    }
    let mut mixer = AutoMix::default();
    let mut out = vec![Vec::with_capacity(host_input.len()); case.buses.len()];
    in_blocks(host_input.len(), |start, end| {
        let block: Vec<Vec<f64>> = inputs.iter().map(|input| if input.is_empty() { Vec::new() } else { input[start..end].to_vec() }).collect();
        let mut buses = vec![vec![0.0; end - start]; BUSES];
        mixer.mix(&block, &case.setup, case.hold, &mut buses);
        for (measured, &bus_index) in out.iter_mut().zip(&case.buses) {
            measured.extend(&buses[bus_index]);
        }
    });
    out
}

/// Gives the report of one case: its impulse response and its steps on each measured bus.
fn report(case: &Case) -> Value {
    let names: Vec<String> = case.buses.iter().map(|bus_index| format!("BUS {}", bus_index + 1)).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    json!({"impulse": impulse_report(&run(case, &impulse()), &names), "steps": wbs_golden::steps_report(&run(case, &staircase()))})
}

/// Checks each case against its golden file.
#[test]
fn every_setup_matches_its_golden_file() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut failures = Vec::new();
    for case in cases() {
        failures.extend(check(&folder, case.name, &report(&case), &report(&case), "wbs-a566"));
    }
    assert!(failures.is_empty(), "golden files:\n  {}", failures.join("\n  "));
}

/// Checks that LAST MICROPHONE HOLD changes the sound (else `hold-on` and `hold-off` test one thing twice).
#[test]
fn hold_changes_the_sound() {
    let all_cases = cases();
    let on = all_cases.iter().find(|case| case.name == "hold-on").map(report);
    let off = all_cases.iter().find(|case| case.name == "hold-off").map(report);
    assert!(differs(&on.unwrap_or_default(), &off.unwrap_or_default()));
}
