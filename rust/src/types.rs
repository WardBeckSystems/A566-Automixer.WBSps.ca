// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The typed GET /api/a566 reply (XTM.WBSps.ca#22: one typed state schema for the faces and the crates).
//!
//! Why: the face (web/a566.ts) reads this reply. These structs give its JSON Schema (`schema/a566.schema.json`,
//! written by the test `schema_is_current`), and the XTM makes the TypeScript types of the face from that file
//! (XTM tools/gen-types.mjs → web/api-types.ts). A field renamed here then fails `npx tsc --noEmit` in the XTM.
//!
//! The JSON is the same as the `json!` reply before: the same keys in the same order (serde_json preserve_order).
//! The test `same_json_as_before` checks it.
//!
//! The names of the structs are the names of the TypeScript types.

use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeMap;

/// The group of an input. Why: A, B and C are three automixers; X is the ducker.
#[derive(Serialize, JsonSchema, Clone, Copy, Debug, PartialEq, Default)]
pub enum Group {
    #[default]
    A,
    B,
    C,
    /// The DUCKER: it goes down by `duck_db` while a person in A … C talks.
    X,
}

/// One input (one module). Why: the module draws itself from it.
#[derive(Serialize, JsonSchema)]
pub struct AmCh {
    /// The input, 1 … 8.
    pub ch: usize,
    /// HOST, SIDEKICK, GUEST 1 … 4, REMOTE 1, 2.
    pub name: String,
    /// The MXL flow of the input ("" for none).
    pub flow: String,
    /// The name of the flow, as its sender gives it.
    pub label: String,
    /// SENSITIVITY, dB (−20 … +20).
    pub sens_db: f64,
    /// WEIGHT, dB (−20 … +10).
    pub weight_db: f64,
    /// FOCUS 0 … 1: the whole band … the voice band only.
    pub focus: f64,
    pub mute: bool,
    /// In the automix (false: removed, straight through).
    pub auto: bool,
    pub group: Group,
    /// The dip of the DUCKER, dB (−40 … 0).
    pub duck_db: f64,
    /// The mix assigns, BUS 1 … 4.
    pub buses: [bool; 4],
    /// DIALOG: a person talks into it now.
    pub dialog: bool,
    /// The peak of the input after SENSITIVITY, dBFS (−120 for silence).
    pub dbfs: f64,
    /// The automix gain now, dB (−120 for none).
    pub gain_db: f64,
}

/// One bus output. Why: the BUS OUTPUT knobs and meters draw from it.
#[derive(Serialize, JsonSchema)]
pub struct Bus {
    /// The MXL flow of the bus (wbs-a566-bus1 … 4).
    pub flow: String,
    /// OUTPUT, dB (−80 = OFF … +10).
    pub out_db: f64,
    /// The peak of the bus, dBFS.
    pub dbfs: f64,
}

/// The GET /api/a566 reply: the inputs, HOLD, NOM of each group, the buses and the error.
///
/// Why: the face polls it, and the signal path and the parameters read it.
#[derive(Serialize, JsonSchema)]
pub struct A566 {
    pub channels: Vec<AmCh>,
    /// LAST MIC HOLD: in silence the gains stay where the last talker left them.
    pub hold: bool,
    /// NOM of each automixer A, B, C: the number of open microphones the mix is equal to.
    pub nom: BTreeMap<String, f64>,
    /// GATED (true) or gain SHARING (false), for each group A, B, C (XTM#132).
    pub gated: BTreeMap<String, bool>,
    /// GATED: OFF ATTENUATION, dB (−80 … 0), how far a closed mic goes down.
    pub gate_off_db: f64,
    pub buses: Vec<Bus>,
    /// The last error ("" for none).
    pub error: String,
}
