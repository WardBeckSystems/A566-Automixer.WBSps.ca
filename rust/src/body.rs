// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The typed POST /api/a566 body and its parse (XTM.WBSps.ca#22: one typed state schema for the faces and the crates).
//!
//! Why: the face (web/a566.ts `set`) sends these bodies. Their JSON (JavaScript Object Notation) Schema (`schema/a566-post.schema.json`, written by
//! the test `post_schema_is_current`) gives the face its TypeScript types (XTM (Ward-Beck XTM console) tools/gen-types.mjs →
//! web/api-types.ts), so a key renamed here fails `npx tsc --noEmit` in the XTM.
//!
//! `parse` reads a body as loosely as `post` read it before: a switch takes any value (`wbs_values::is_switched_on`: the
//! parameters of IS-07, IS-12 and LOGIC send 1 / 0 and "on"), a number is clamped to its range, `group` is any case,
//! and `buses` is `[bool ×4]` or `{"n": bool}`. The error texts are the same. The test `typed_bodies_parse_back` sends
//! each typed body through `parse`, so a key of the schema that `parse` does not read fails it.
//!
//! The names of the structs are the names of the TypeScript types.

use crate::types::Group;
use crate::{bus_flow, pilot_flow, BUSES, DUCKER, DUCK_RANGE, GATE_OFF_RANGE, GROUPS, INPUTS, NAMES, OUT_RANGE, SENS_RANGE, WEIGHT_RANGE};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The mix assigns of an input in a POST. Why: the face sends all four; the parameter registry sets one at a time.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone)]
#[serde(untagged)]
pub enum BusesSet {
    /// BUS 1 … 4 (more are ignored, fewer are off).
    All(Vec<bool>),
    /// BUS n only: {"n": boolean}, n 1 … 4.
    Some(BTreeMap<String, bool>),
}

/// A change to one input: `ch` and the keys that change. Why: the knobs, keys and pick of a module send it.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone, Default)]
#[serde(rename = "AmChSet")]
pub struct AutomixChannelSet {
    /// The input, 1 … 8.
    #[serde(rename = "ch")]
    pub channel: usize,
    /// The MXL (Media eXchange Layer) flow ("" for none). It cannot be a bus of the rack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// SENSITIVITY, decibels (−20 … +20).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "sens_db")]
    pub sensitivity_decibels: Option<f64>,
    /// WEIGHT, decibels (−20 … +10).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "weight_db")]
    pub weight_decibels: Option<f64>,
    /// FOCUS, 0 … 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mute: Option<bool>,
    /// In the automix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    /// The dip of the DUCKER, decibels (−40 … 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "duck_db")]
    pub duck_decibels: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buses: Option<BusesSet>,
}

/// A change to the rack: HOLD, and / or the OUTPUT of one bus. Why: the HOLD key and the BUS OUTPUT knobs send it.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone, Default)]
pub struct RackSet {
    /// LAST MICROPHONE HOLD.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<bool>,
    /// The bus of `out_db`, 1 … 4.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bus: Option<usize>,
    /// OUTPUT, decibels (−80 = OFF … +10). It needs `bus`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "out_db")]
    pub output_decibels: Option<f64>,
    /// GATED (true) or SHARING (false), by group letter: {"A": true} (XTM#132).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gated: Option<BTreeMap<String, bool>>,
    /// GATED: OFF ATTENUATION, decibels (−80 … 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "gate_off_db")]
    pub gate_off_decibels: Option<f64>,
}

/// The POST /api/a566 body: one input (with `ch`), or the rack. Why: `post` applies one of them.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone)]
#[serde(untagged)]
pub enum A566Post {
    Channel(AutomixChannelSet),
    Rack(RackSet),
}

/// Reads the number `k` from a POST body and clamps it to `r`. Gives None when the key is not there.
///
/// Why: each number of a POST has a range, and a value that is not a number is an error.
fn read_number(body_fields: &Map<String, Value>, key: &str, range: [f64; 2]) -> Result<Option<f64>, String> {
    match body_fields.get(key) {
        None => Ok(None),
        Some(value) => value.as_f64().map(|number| Some(number.clamp(range[0], range[1]))).ok_or_else(|| format!("{key} must be a number ({} … {})", range[0], range[1])),
    }
}

/// Reads `buses`: `[bool ×4]` or `{"n": bool}`, each value truthy. Why: the face and the parameters send both forms.
fn buses(assigns_value: &Value) -> Result<BusesSet, String> {
    if let Some(by_bus) = assigns_value.as_object() {
        let mut assigns = BTreeMap::new();
        for (bus_number, on) in by_bus {
            bus_number.parse::<usize>().ok().filter(|bus_number| (1..=BUSES).contains(bus_number)).ok_or("buses {n: bool}: n is 1 … 4")?;
            assigns.insert(bus_number.clone(), wbs_values::is_switched_on(on));
        }
        return Ok(BusesSet::Some(assigns));
    }
    let list = assigns_value.as_array().ok_or("buses must be [bool ×4] or {n: bool}")?;
    Ok(BusesSet::All(list.iter().take(BUSES).map(wbs_values::is_switched_on).collect()))
}

/// Reads a POST /api/a566 body, whole, before anything changes.
///
/// Why: `post` applies only the typed body, so a bad key leaves the rack as it was.
pub fn parse(body_fields: &Map<String, Value>) -> Result<A566Post, String> {
    if let Some(channel_value) = body_fields.get("ch") {
        let channel = channel_value.as_u64().filter(|number| (1..=INPUTS as u64).contains(number)).ok_or("ch must be 1 … 8")? as usize;
        let flow = match body_fields.get("flow") {
            None => None,
            Some(flow_id) => {
                let flow_id = flow_id.as_str().ok_or("flow must be a flow id or \"\"")?.trim().to_string();
                if (0..BUSES).any(|bus_index| bus_flow(bus_index) == flow_id) || (0..INPUTS).any(|input_index| pilot_flow(input_index) == flow_id) {
                    return Err(format!("{} cannot take the bucket's own output", NAMES[channel - 1]));
                }
                Some(flow_id)
            }
        };
        let sensitivity_decibels = read_number(body_fields, "sens_db", SENS_RANGE)?;
        let weight_decibels = read_number(body_fields, "weight_db", WEIGHT_RANGE)?;
        let focus = read_number(body_fields, "focus", [0.0, 1.0])?;
        let duck_decibels = read_number(body_fields, "duck_db", DUCK_RANGE)?;
        let group = match body_fields.get("group") {
            None => None,
            Some(group_value) => {
                let group_index = group_value.as_str().map(|text| text.trim().to_ascii_uppercase()).and_then(|letter| GROUPS.iter().position(|name| *name == letter));
                Some([Group::A, Group::B, Group::C, Group::X][group_index.ok_or("group must be A, B, C or X")?])
            }
        };
        let buses = body_fields.get("buses").map(buses).transpose()?;
        let (mute, auto) = (body_fields.get("mute").map(wbs_values::is_switched_on), body_fields.get("auto").map(wbs_values::is_switched_on));
        return Ok(A566Post::Channel(AutomixChannelSet { channel, flow, sensitivity_decibels, weight_decibels, focus, mute, auto, group, duck_decibels, buses }));
    }
    let output_decibels = read_number(body_fields, "out_db", OUT_RANGE)?;
    let bus = match body_fields.get("bus") {
        None => None,
        Some(bus_value) => Some(bus_value.as_u64().filter(|number| (1..=BUSES as u64).contains(number)).ok_or("bus must be 1 … 4")? as usize),
    };
    if output_decibels.is_some() && bus.is_none() {
        return Err("out_db needs its bus (1 … 4)".into());
    }
    let gated = match body_fields.get("gated") {
        None => None,
        Some(gated_value) => {
            let by_group = gated_value.as_object().ok_or("gated must be {\"A\": bool, …}")?;
            let mut gated_groups = BTreeMap::new();
            for (letter, on) in by_group {
                let letter = letter.trim().to_ascii_uppercase();
                if !GROUPS[..DUCKER].contains(&letter.as_str()) {
                    return Err("gated: the groups are A, B and C".into());
                }
                gated_groups.insert(letter, wbs_values::is_switched_on(on));
            }
            Some(gated_groups)
        }
    };
    let gate_off_decibels = read_number(body_fields, "gate_off_db", GATE_OFF_RANGE)?;
    Ok(A566Post::Rack(RackSet { hold: body_fields.get("hold").map(wbs_values::is_switched_on), bus, output_decibels, gated, gate_off_decibels }))
}
