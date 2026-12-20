// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of the rack in a566.json, beside the log.
//!
//! Why a separate file: the save and the restore are one job, apart from the API and the mixer. lib.rs calls `save`
//! after each POST and `restore` from `start`.

use crate::{rack, BUSES, DUCKER, DUCK_RANGE, GATE_OFF_DECIBELS, GATE_OFF_RANGE, GROUPS, INPUTS, OUT_RANGE, SENS_RANGE, WEIGHT_RANGE};
use serde_json::{json, Value};
use std::path::PathBuf;
use wbs_rackio::lock;

/// Gives the path of a566.json, beside the log. Why: the settings stay with the Tap's other files.
fn file() -> PathBuf {
    wbs_log::log_path().with_file_name("a566.json")
}

/// Writes the settings of the rack to a566.json. Why: the rack must come back the same after a restart.
pub(crate) fn save() {
    let v = {
        let r = lock(rack());
        json!({"hold": r.hold, "out_db": r.out_db, "gated": r.gated, "gate_off_db": r.gate_off_db,
            "channels": r.inputs.iter().map(|s| json!({"flow": s.flow, "sens_db": s.sens_db, "weight_db": s.weight_db, "focus": s.focus, "mute": s.mute, "auto": s.auto,
                "group": GROUPS[s.group.min(DUCKER)], "duck_db": s.duck_db, "buses": s.buses})).collect::<Vec<_>>()})
    };
    let f = file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap_or_default()) {
        wbs_log::warn("a566", &format!("could not save {}: {e}", f.display()));
    }
}

/// Reads a566.json into the rack, with each value clamped to its range. Why: `start` gives back the saved rack.
pub(crate) fn restore() {
    let Ok(text) = std::fs::read_to_string(file()) else { return };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
    let mut r = lock(rack());
    r.hold = v.get("hold").and_then(Value::as_bool).unwrap_or(true);
    // GATED by group (XTM#132); a file from before it has none: every group SHARING.
    if let Some(a) = v.get("gated").and_then(Value::as_array) {
        for (g, x) in a.iter().take(DUCKER).enumerate() {
            r.gated[g] = x.as_bool().unwrap_or(false);
        }
    }
    r.gate_off_db = v.get("gate_off_db").and_then(Value::as_f64).unwrap_or(GATE_OFF_DECIBELS).clamp(GATE_OFF_RANGE[0], GATE_OFF_RANGE[1]);
    if let Some(a) = v.get("out_db").and_then(Value::as_array) {
        for (j, x) in a.iter().take(BUSES).enumerate() {
            r.out_db[j] = x.as_f64().unwrap_or(0.0).clamp(OUT_RANGE[0], OUT_RANGE[1]);
        }
    }
    let Some(chs) = v.get("channels").and_then(Value::as_array) else { return };
    for (k, x) in chs.iter().take(INPUTS).enumerate() {
        let s = &mut r.inputs[k];
        s.flow = x.get("flow").and_then(Value::as_str).unwrap_or_default().to_string();
        s.sens_db = x.get("sens_db").and_then(Value::as_f64).unwrap_or(0.0).clamp(SENS_RANGE[0], SENS_RANGE[1]);
        s.weight_db = x.get("weight_db").and_then(Value::as_f64).unwrap_or(0.0).clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]);
        s.focus = x.get("focus").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.0, 1.0);
        s.mute = x.get("mute").and_then(Value::as_bool).unwrap_or(false);
        s.auto = x.get("auto").and_then(Value::as_bool).unwrap_or(true);
        s.group = x.get("group").and_then(Value::as_str).and_then(|g| GROUPS.iter().position(|x| *x == g)).unwrap_or(0);
        s.duck_db = x.get("duck_db").and_then(Value::as_f64).unwrap_or(-15.0).clamp(DUCK_RANGE[0], DUCK_RANGE[1]);
        if let Some(a) = x.get("buses").and_then(Value::as_array) {
            for (j, y) in a.iter().take(BUSES).enumerate() {
                s.buses[j] = y.as_bool().unwrap_or(false);
            }
        }
    }
}
