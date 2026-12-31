// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The blocks of the worker in a run that is the same each time, with noise in the inputs: each sample, its place and the
//! meters, compared with `tests/golden/recorded-blocks.json` (WardBeckSystems/WBSps.ca-Site-building-tools#64).
//!
//! The test gives the clock (wbs-pass-proof `TestClock`). The changes come while the clock stands still.
//!
//! A meant change of the sound: `WBS_GOLDEN_BLESS=1 cargo test -p wbs-a566 recorded`, then commit the file. The whole
//! recording: `WBS_RECORD_FILE=<file>`.

use super::tests::rack_in_use;
use super::{AutomixClerk, Worker};
use crate::{rack, Rack, FLOW_REVISION, INPUTS};
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use wbs_pass_proof::{Noise, Recording, TestClock};
use wbs_rackio::block_loop::BlockWorker;
use wbs_rackio::lock;
use wbs_rackio::opener::Opener;

/// The time between two passes, and its frames at 48 kHz.
const STEP: Duration = Duration::from_millis(2);
const STEP_FRAMES: usize = 96;

/// Sends one POST /api/a566 body to the rack.
pub(super) fn post(body: Value) {
    let Value::Object(map): Value = body else { panic!("a body is an object") };
    crate::post(&map).expect("the rack takes the body");
}

/// The rack with its microphones, driven by the test.
pub(super) struct Studio {
    pub(super) worker: Worker,
    sources: Vec<Noise>,
    recording: Recording,
    pass: usize,
    /// The time that the passes took.
    times: Vec<Duration>,
}

impl Studio {
    /// Makes the rack as new, with a flow for each microphone (one is stereo).
    pub(super) fn new() -> Studio {
        *lock(rack()) = Rack::new();
        FLOW_REVISION.fetch_add(1, Ordering::AcqRel);
        TestClock::start_again();
        let mut sources: Vec<Noise> = (1..=INPUTS).map(|number| Noise::new(&format!("test-microphone-{number}"), if number == 3 { 2 } else { 1 }, 0.05 * number as f64)).collect();
        sources.iter_mut().for_each(|source| source.write(STEP_FRAMES)); // their places are the clock's
        let worker = Worker::new(TestClock::now, Opener::new(INPUTS));
        let mut recording = Recording::new("wbs-a566-");
        recording.follow();
        Studio { worker, sources, recording, pass: 0, times: Vec::new() }
    }

    /// Lets the worker take a change of the flows while the clock stands still.
    pub(super) fn settle(&mut self) {
        for _look in 0..2 {
            self.worker.pass();
            self.look();
        }
        self.worker.pass();
        self.recording.take();
    }

    /// Does one look of the opener thread. Why: the test has no thread, so that each run is the same.
    pub(super) fn look(&self) {
        self.worker.opener.desk().look(TestClock::now(), &mut AutomixClerk);
    }

    /// Moves the clock one step on, and writes each source that `runs`.
    pub(super) fn feed(&mut self, runs: impl Fn(usize) -> bool) {
        TestClock::advance(STEP);
        self.pass += 1;
        for (source_index, source) in self.sources.iter_mut().enumerate() {
            // Each source rests one pass in seven, another one each time, and gives its frames on the next.
            let place = (self.pass + source_index) % 7;
            if runs(source_index) && place != 0 {
                source.write(if place == 1 { 2 * STEP_FRAMES } else { STEP_FRAMES });
            }
        }
    }

    /// Does `passes` recorded passes.
    pub(super) fn run(&mut self, passes: usize, runs: impl Fn(usize) -> bool) {
        for _pass in 0..passes {
            self.feed(&runs);
            let started = Instant::now();
            self.worker.pass();
            self.times.push(started.elapsed());
            self.look();
            self.recording.take();
        }
    }

    /// Patches the eight microphones: the groups, the ducker, a manual one, and the buses.
    pub(super) fn patch(&self) {
        for channel in 1..=8 {
            post(json!({"ch": channel, "flow": format!("test-microphone-{channel}")}));
        }
        post(json!({"ch": 2, "sens_db": 6.0, "weight_db": 3.0, "buses": [true, true, false, false]}));
        post(json!({"ch": 3, "group": "B"}));
        post(json!({"ch": 4, "group": "B", "focus": 1.0}));
        post(json!({"ch": 5, "auto": false, "buses": [false, false, true, false]}));
        post(json!({"ch": 6, "mute": true}));
        post(json!({"ch": 8, "group": "X"}));
        post(json!({"gated": {"B": true}}));
    }

    /// Makes the source `source_index` again, with `channels` channels, as its writer does.
    pub(super) fn make_again(&mut self, source_index: usize, channels: usize) {
        let name = self.sources[source_index].flow.flow_id.clone();
        let before = std::mem::replace(&mut self.sources[source_index], Noise::new(&name, channels, 0.2));
        before.flow.close();
        self.sources[source_index].write(STEP_FRAMES); // its place is the clock's before the worker opens it
    }

    /// Gives the digest of each output flow until now, and the reply of GET /api/a566.
    fn result(&self) -> Value {
        let status = crate::status();
        // As text: no reading of numbers can change it.
        let channels: Vec<String> = status["channels"].as_array().expect("a list").iter().map(|channel| format!("{} {} {}", channel["label"], channel["dbfs"], channel["gain_db"])).collect();
        json!({"flows": self.recording.digests(), "channels": channels, "nom": status["nom"].to_string(), "buses": status["buses"].to_string(), "error": status["error"]})
    }
}

#[test]
fn the_recorded_blocks_are_the_same() {
    let _alone = rack_in_use();
    let mut results = Map::new();
    let mut studio = Studio::new();
    studio.run(30, |_| true); // no input: the wall clock
    studio.patch();
    studio.settle();
    studio.run(300, |_| true);
    results.insert("patched".into(), studio.result());

    // Moves of the controls, then two microphones stop: the first is the clock.
    post(json!({"ch": 2, "sens_db": -6.0}));
    post(json!({"ch": 6, "mute": false}));
    post(json!({"bus": 1, "out_db": -10.0}));
    post(json!({"hold": false}));
    studio.run(200, |_| true);
    studio.run(200, |source_index| source_index != 0 && source_index != 3);
    studio.run(100, |_| true);
    results.insert("moved".into(), studio.result());

    // A flow that its writer makes again. A worker may try to open a flow only once a second.
    TestClock::advance(Duration::from_secs(1));
    studio.make_again(1, 2);
    studio.settle();
    // Another flow, one that is not there, and one taken away. No frames are due while the worker looks for them: until it
    // knows that a flow is not there, it may take it as silent.
    post(json!({"ch": 1, "flow": "test-microphone-5"}));
    post(json!({"ch": 3, "flow": "test-missing"}));
    post(json!({"ch": 4, "flow": ""}));
    studio.settle();
    studio.run(300, |_| true);
    results.insert("rewired".into(), studio.result());

    studio.recording.write_file();
    *lock(rack()) = Rack::new();
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/recorded-blocks.json");
    Recording::check(&golden, &Value::Object(results));
}

/// The time of one pass with eight microphones. It proves nothing: it prints.
/// `cargo test --release -p wbs-a566 pass_time -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn pass_time() {
    let _alone = rack_in_use();
    let mut studio = Studio::new();
    studio.patch();
    studio.settle();
    studio.run(500, |_| true);
    for round in 1..=3 {
        studio.times.clear();
        studio.run(5000, |_| true);
        studio.times.sort();
        let at = |part: f64| studio.times[((studio.times.len() - 1) as f64 * part) as usize];
        println!("round {round}: 5000 passes of 2 milliseconds: mean {:?}, middle {:?}, 99 % {:?}, longest {:?}", studio.times.iter().sum::<Duration>() / 5000, at(0.5), at(0.99), at(1.0));
    }
    *lock(rack()) = Rack::new();
}
