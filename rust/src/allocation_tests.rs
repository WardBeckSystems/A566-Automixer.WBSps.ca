// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The proof that a warm pass of the worker allocates nothing, frees nothing and opens no file
//! (WardBeckSystems/WBSps.ca-Site-building-tools#64). The looks of the opener thread run between the passes, not counted.

use super::recording_tests::{post, Studio};
use super::tests::rack_in_use;
use crate::{rack, Rack};
use serde_json::json;
use std::time::{Duration, Instant};
use wbs_pass_proof::{watch, Counting, Found};
use wbs_rackio::block_loop::BlockWorker;
use wbs_rackio::lock;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Checks `passes` passes, each by itself.
fn check(studio: &mut Studio, passes: usize, when: &str) {
    for pass in 0..passes {
        studio.feed(|_| true);
        let found = watch(|| {
            studio.worker.pass();
        });
        assert_eq!(found, Found::NOTHING, "{when}, pass {pass}");
        studio.look();
    }
}

#[test]
fn a_warm_pass_allocates_nothing_and_opens_no_file() {
    let _alone = rack_in_use();
    let mut studio = Studio::new();
    studio.settle();
    check(&mut studio, 100, "with no input");
    studio.patch();
    // Longer than a second of real time: the reader marks are due in it.
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1200) {
        check(&mut studio, 50, "with eight inputs");
    }
    post(json!({"ch": 2, "sens_db": -6.0}));
    post(json!({"ch": 1, "flow": "test-microphone-5"}));
    post(json!({"ch": 3, "flow": "test-missing"}));
    post(json!({"ch": 4, "flow": ""}));
    studio.make_again(1, 2);
    check(&mut studio, 600, "after a change of the inputs");
    assert!(studio.worker.readers[1].reader.as_ref().is_some_and(|reader| reader.reader().channels() == 2), "the new flow is read");
    *lock(rack()) = Rack::new();
}
