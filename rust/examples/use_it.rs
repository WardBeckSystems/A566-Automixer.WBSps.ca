// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! One person talks into the first of two microphones: the automixer gives that microphone the gain.

use wbs_a566::{AutoMix, Setup};

fn main() {
    let mut mixer = AutoMix::new(48_000);
    let voice: Vec<f64> = (0..48_000).map(|sample_index| 0.1 * (sample_index as f64 * 0.13).sin()).collect(); // 1 s near 1 kHz
    let room = voice.iter().map(|sample| sample * 0.03).collect(); // the same voice, 30 decibels down, in the second microphone
    let mut buses = vec![vec![0.0; voice.len()]; 4];
    let setup = Setup::default(); // each input on BUS 1, in AUTO, in group A
    mixer.mix(&[voice, room], &setup, false, &mut buses);
    println!("the mix is equal to {:.2} open microphones", mixer.open_microphones(&setup.group, 0)); // near 1, not 2
}
