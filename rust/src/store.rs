// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of the rack in a566.json, beside the log.
//!
//! Why a separate file: the save and the restore are one job, apart from the API (Application Programming Interface) and the mixer. lib.rs calls `save`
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
    let settings = {
        let rack_state = lock(rack());
        json!({"hold": rack_state.hold, "out_db": rack_state.output_decibels, "gated": rack_state.gated, "gate_off_db": rack_state.gate_off_decibels,
            "channels": rack_state.inputs.iter().map(|input| json!({"flow": input.flow, "sens_db": input.sensitivity_decibels, "weight_db": input.weight_decibels, "focus": input.focus, "mute": input.mute, "auto": input.auto,
                "group": GROUPS[input.group.min(DUCKER)], "duck_db": input.duck_decibels, "buses": input.buses})).collect::<Vec<_>>()})
    };
    let path = file();
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    if let Err(error) = std::fs::write(&path, serde_json::to_string_pretty(&settings).unwrap_or_default()) {
        wbs_log::warn("a566", &format!("could not save {}: {error}", path.display()));
    }
}

/// Reads a566.json into the rack, with each value clamped to its range. Why: `start` gives back the saved rack.
pub(crate) fn restore() {
    let Ok(text) = std::fs::read_to_string(file()) else { return };
    let Ok(settings) = serde_json::from_str::<Value>(&text) else { return };
    let mut rack_state = lock(rack());
    rack_state.hold = settings.get("hold").and_then(Value::as_bool).unwrap_or(true);
    // GATED by group (XTM (Ward-Beck XTM console) #132); a file from before it has none: every group SHARING.
    if let Some(gated_list) = settings.get("gated").and_then(Value::as_array) {
        for (group_index, value) in gated_list.iter().take(DUCKER).enumerate() {
            rack_state.gated[group_index] = value.as_bool().unwrap_or(false);
        }
    }
    rack_state.gate_off_decibels = settings.get("gate_off_db").and_then(Value::as_f64).unwrap_or(GATE_OFF_DECIBELS).clamp(GATE_OFF_RANGE[0], GATE_OFF_RANGE[1]);
    if let Some(output_list) = settings.get("out_db").and_then(Value::as_array) {
        for (bus_index, value) in output_list.iter().take(BUSES).enumerate() {
            rack_state.output_decibels[bus_index] = value.as_f64().unwrap_or(0.0).clamp(OUT_RANGE[0], OUT_RANGE[1]);
        }
    }
    let Some(channels) = settings.get("channels").and_then(Value::as_array) else { return };
    for (input_index, saved) in channels.iter().take(INPUTS).enumerate() {
        let input = &mut rack_state.inputs[input_index];
        input.flow = saved.get("flow").and_then(Value::as_str).unwrap_or_default().to_string();
        input.sensitivity_decibels = saved.get("sens_db").and_then(Value::as_f64).unwrap_or(0.0).clamp(SENS_RANGE[0], SENS_RANGE[1]);
        input.weight_decibels = saved.get("weight_db").and_then(Value::as_f64).unwrap_or(0.0).clamp(WEIGHT_RANGE[0], WEIGHT_RANGE[1]);
        input.focus = saved.get("focus").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.0, 1.0);
        input.mute = saved.get("mute").and_then(Value::as_bool).unwrap_or(false);
        input.auto = saved.get("auto").and_then(Value::as_bool).unwrap_or(true);
        input.group = saved.get("group").and_then(Value::as_str).and_then(|letter| GROUPS.iter().position(|name| *name == letter)).unwrap_or(0);
        input.duck_decibels = saved.get("duck_db").and_then(Value::as_f64).unwrap_or(-15.0).clamp(DUCK_RANGE[0], DUCK_RANGE[1]);
        if let Some(assign_list) = saved.get("buses").and_then(Value::as_array) {
            for (bus_index, value) in assign_list.iter().take(BUSES).enumerate() {
                input.buses[bus_index] = value.as_bool().unwrap_or(false);
            }
        }
    }
}
