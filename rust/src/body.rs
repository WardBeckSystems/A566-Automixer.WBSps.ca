// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The typed POST /api/a566 body and its parse (XTM.WBSps.ca#22: one typed state schema for the faces and the crates).
//!
//! Why: the face (web/a566.ts `set`) sends these bodies. Their JSON Schema (`schema/a566-post.schema.json`, written by
//! the test `post_schema_is_current`) gives the face its TypeScript types (XTM tools/gen-types.mjs →
//! web/api-types.ts), so a key renamed here fails `npx tsc --noEmit` in the XTM.
//!
//! `parse` reads a body as loosely as `post` read it before: a switch takes any value (`wbs_pyshim::truthy`: the
//! parameters of IS-07, IS-12 and LOGIC send 1 / 0 and "on"), a number is clamped to its range, `group` is any case,
//! and `buses` is `[bool ×4]` or `{"n": bool}`. The error texts are the same. The test `typed_bodies_parse_back` sends
//! each typed body through `parse`, so a key of the schema that `parse` does not read fails it.
//!
//! The names of the structs are the names of the TypeScript types.

use crate::types::Group;
use crate::{bus_flow, BUSES, DUCKER, DUCK_RANGE, GATE_OFF_RANGE, GROUPS, INPUTS, NAMES, OUT_RANGE, SENS_RANGE, WEIGHT_RANGE};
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
    /// BUS n only: {"n": bool}, n 1 … 4.
    Some(BTreeMap<String, bool>),
}

/// A change to one input: `ch` and the keys that change. Why: the knobs, keys and pick of a module send it.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone, Default)]
pub struct AmChSet {
    /// The input, 1 … 8.
    pub ch: usize,
    /// The MXL flow ("" for none). It cannot be a bus of the rack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// SENSITIVITY, dB (−20 … +20).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sens_db: Option<f64>,
    /// WEIGHT, dB (−20 … +10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_db: Option<f64>,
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
    /// The dip of the DUCKER, dB (−40 … 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duck_db: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buses: Option<BusesSet>,
}

/// A change to the rack: HOLD, and / or the OUTPUT of one bus. Why: the HOLD key and the BUS OUTPUT knobs send it.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone, Default)]
pub struct RackSet {
    /// LAST MIC HOLD.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<bool>,
    /// The bus of `out_db`, 1 … 4.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bus: Option<usize>,
    /// OUTPUT, dB (−80 = OFF … +10). It needs `bus`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_db: Option<f64>,
    /// GATED (true) or SHARING (false), by group letter: {"A": true} (XTM#132).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gated: Option<BTreeMap<String, bool>>,
    /// GATED: OFF ATTENUATION, dB (−80 … 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_off_db: Option<f64>,
}

/// The POST /api/a566 body: one input (with `ch`), or the rack. Why: `post` applies one of them.
#[derive(Serialize, JsonSchema, Debug, PartialEq, Clone)]
#[serde(untagged)]
pub enum A566Post {
    Ch(AmChSet),
    Rack(RackSet),
}

/// Reads the number `k` from a POST body and clamps it to `r`. Gives None when the key is not there.
///
/// Why: each number of a POST has a range, and a value that is not a number is an error.
fn num(d: &Map<String, Value>, k: &str, r: [f64; 2]) -> Result<Option<f64>, String> {
    match d.get(k) {
        None => Ok(None),
        Some(v) => v.as_f64().map(|x| Some(x.clamp(r[0], r[1]))).ok_or_else(|| format!("{k} must be a number ({} … {})", r[0], r[1])),
    }
}

/// Reads `buses`: `[bool ×4]` or `{"n": bool}`, each value truthy. Why: the face and the parameters send both forms.
fn buses(v: &Value) -> Result<BusesSet, String> {
    if let Some(o) = v.as_object() {
        let mut m = BTreeMap::new();
        for (n, x) in o {
            n.parse::<usize>().ok().filter(|n| (1..=BUSES).contains(n)).ok_or("buses {n: bool}: n is 1 … 4")?;
            m.insert(n.clone(), wbs_pyshim::truthy(x));
        }
        return Ok(BusesSet::Some(m));
    }
    let a = v.as_array().ok_or("buses must be [bool ×4] or {n: bool}")?;
    Ok(BusesSet::All(a.iter().take(BUSES).map(wbs_pyshim::truthy).collect()))
}

/// Reads a POST /api/a566 body, whole, before anything changes.
///
/// Why: `post` applies only the typed body, so a bad key leaves the rack as it was.
pub fn parse(d: &Map<String, Value>) -> Result<A566Post, String> {
    if let Some(c) = d.get("ch") {
        let ch = c.as_u64().filter(|n| (1..=INPUTS as u64).contains(n)).ok_or("ch must be 1 … 8")? as usize;
        let flow = match d.get("flow") {
            None => None,
            Some(v) => {
                let v = v.as_str().ok_or("flow must be a flow id or \"\"")?.trim().to_string();
                if (0..BUSES).any(|j| bus_flow(j) == v) {
                    return Err(format!("{} cannot take the bucket's own output", NAMES[ch - 1]));
                }
                Some(v)
            }
        };
        let sens_db = num(d, "sens_db", SENS_RANGE)?;
        let weight_db = num(d, "weight_db", WEIGHT_RANGE)?;
        let focus = num(d, "focus", [0.0, 1.0])?;
        let duck_db = num(d, "duck_db", DUCK_RANGE)?;
        let group = match d.get("group") {
            None => None,
            Some(v) => {
                let g = v.as_str().map(|x| x.trim().to_ascii_uppercase()).and_then(|x| GROUPS.iter().position(|g| *g == x));
                Some([Group::A, Group::B, Group::C, Group::X][g.ok_or("group must be A, B, C or X")?])
            }
        };
        let buses = d.get("buses").map(buses).transpose()?;
        let (mute, auto) = (d.get("mute").map(wbs_pyshim::truthy), d.get("auto").map(wbs_pyshim::truthy));
        return Ok(A566Post::Ch(AmChSet { ch, flow, sens_db, weight_db, focus, mute, auto, group, duck_db, buses }));
    }
    let out_db = num(d, "out_db", OUT_RANGE)?;
    let bus = match d.get("bus") {
        None => None,
        Some(v) => Some(v.as_u64().filter(|n| (1..=BUSES as u64).contains(n)).ok_or("bus must be 1 … 4")? as usize),
    };
    if out_db.is_some() && bus.is_none() {
        return Err("out_db needs its bus (1 … 4)".into());
    }
    let gated = match d.get("gated") {
        None => None,
        Some(v) => {
            let o = v.as_object().ok_or("gated must be {\"A\": bool, …}")?;
            let mut m = BTreeMap::new();
            for (g, x) in o {
                let g = g.trim().to_ascii_uppercase();
                if !GROUPS[..DUCKER].contains(&g.as_str()) {
                    return Err("gated: the groups are A, B and C".into());
                }
                m.insert(g, wbs_pyshim::truthy(x));
            }
            Some(m)
        }
    };
    let gate_off_db = num(d, "gate_off_db", GATE_OFF_RANGE)?;
    Ok(A566Post::Rack(RackSet { hold: d.get("hold").map(wbs_pyshim::truthy), bus, out_db, gated, gate_off_db }))
}
