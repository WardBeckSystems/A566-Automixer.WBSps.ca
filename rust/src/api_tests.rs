// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The tests of the typed GET /api/a566 reply (types.rs) and POST body (body.rs), XTM.WBSps.ca#22.
//!
//! - `same_json_as_before`: the typed reply gives the same JSON (JavaScript Object Notation) as the `json!` reply before it, so the face does not
//!   change.
//! - `schema_is_current`, `post_schema_is_current`: schema/a566.schema.json and a566-post.schema.json are the schemas
//!   of the reply and the body now. A change to types.rs or body.rs fails them until the files are written again:
//!   `WBS_SCHEMA_BLESS=1 cargo test -p wbs-a566 schema_is_current`, then commit the files and run
//!   `node tools/gen-types.mjs` in the XTM (Ward-Beck XTM console).
//! - `typed_bodies_parse_back`, `parse_is_loose_and_whole`: `parse` reads every key of the schema, as loosely as
//!   before, with the same errors.

use super::*;

/// Gives the reply of rack `r` as the `json!` code gave it before types.rs (kept here word for word).
///
/// Why: `same_json_as_before` compares the typed reply with it.
fn json_before(rack_state: &Rack) -> Value {
    let channels: Vec<Value> = rack_state
        .inputs
        .iter()
        .enumerate()
        .map(|(input_index, input)| {
            let gain = rack_state.mix.gain[input_index];
            json!({"ch": input_index + 1, "name": NAMES[input_index], "flow": input.flow, "label": input.label, "sens_db": input.sensitivity_decibels, "weight_db": input.weight_decibels,
                "focus": input.focus, "mute": input.mute, "auto": input.auto, "group": GROUPS[input.group.min(DUCKER)], "duck_db": input.duck_decibels, "buses": input.buses, "dialog": rack_state.mix.dialog(input_index), "dbfs": peak_decibels(input.peak.first().copied().unwrap_or(0.0)),
                "gain_db": if gain > 1e-6 { (20.0 * gain.log10() * 10.0).round() / 10.0 } else { -120.0 }})
        })
        .collect();
    let group: [usize; INPUTS] = std::array::from_fn(|input_index| rack_state.inputs[input_index].group);
    let nom: Map<String, Value> = (0..DUCKER).map(|group_index| (GROUPS[group_index].to_string(), json!((rack_state.mix.open_microphones(&group, group_index) * 10.0).round() / 10.0))).collect();
    let buses: Vec<Value> = (0..BUSES)
        .map(|bus_index| json!({"flow": bus_flow(bus_index), "out_db": rack_state.output_decibels[bus_index], "dbfs": peak_decibels(rack_state.out_peak[bus_index].first().copied().unwrap_or(0.0))}))
        .collect();
    // GATED by group and OFF ATTENUATION came after (XTM#132): the face reads them beside NOM (Number of Open Microphones).
    let gated: Map<String, Value> = (0..DUCKER).map(|group_index| (GROUPS[group_index].to_string(), json!(rack_state.gated[group_index]))).collect();
    json!({"channels": channels, "hold": rack_state.hold, "nom": nom, "gated": gated, "gate_off_db": rack_state.gate_off_decibels, "buses": buses, "error": rack_state.error})
}

/// Checks that the typed reply is the same JSON text (keys, order, numbers) as before, for a new rack and a changed one.
#[test]
fn same_json_as_before() {
    let mut rack_state = Rack::new();
    let text = |rack_state: &Rack| (serde_json::to_string(&reply(rack_state)).unwrap(), serde_json::to_string(&json_before(rack_state)).unwrap());
    let (now, before) = text(&rack_state);
    assert_eq!(now, before);
    let input = &mut rack_state.inputs[3];
    input.flow = "wbs-test".into();
    input.label = "TEST".into();
    input.sensitivity_decibels = 4.5;
    input.focus = 0.25;
    input.mute = true;
    input.group = 3;
    input.buses = [false, true, false, true];
    input.peak = vec![0.5];
    rack_state.mix.gain[3] = 0.5;
    rack_state.inputs[1].group = 1;
    rack_state.hold = false;
    rack_state.output_decibels[2] = -6.0;
    rack_state.out_peak[2] = vec![0.1];
    rack_state.error = "an error".into();
    let (now, before) = text(&rack_state);
    assert_eq!(now, before);
}

/// Checks that a schema file is `now`, or writes it under `WBS_SCHEMA_BLESS=1`. Why: both schema tests share it.
fn check_schema(file: &str, now: String, test: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema").join(file);
    if std::env::var("WBS_SCHEMA_BLESS").is_ok_and(|value| value == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &now).unwrap();
        return;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(stored == now, "{} is not current: WBS_SCHEMA_BLESS=1 cargo test -p wbs-a566 {test}, then node tools/gen-types.mjs in the XTM", path.display());
}

/// Checks that schema/a566.schema.json is the JSON Schema of the reply now.
///
/// Why: the XTM makes the TypeScript types of the face from this file; a change here that is not committed would
/// leave the face on the old types.
#[test]
fn schema_is_current() {
    check_schema("a566.schema.json", serde_json::to_string_pretty(&schemars::schema_for!(types::A566)).unwrap() + "\n", "schema_is_current");
}

/// Checks that schema/a566-post.schema.json is the JSON Schema of the POST body now.
///
/// Why: the XTM makes the TypeScript type of the face's `set` from this file.
#[test]
fn post_schema_is_current() {
    // A key not sent is no change, and null is not a value: an Option is its type alone, not [T, null].
    let generator = schemars::gen::SchemaSettings::draft07().with(|settings| settings.option_add_null_type = false).into_generator();
    check_schema("a566-post.schema.json", serde_json::to_string_pretty(&generator.into_root_schema_for::<body::A566Post>()).unwrap() + "\n", "post_schema_is_current");
}

/// Checks that each typed POST body, as JSON, parses back to itself: every key of the schema is read by `parse`.
///
/// Why: `post` applies only what `parse` gives; a key renamed in body.rs but not in `parse` would be dropped.
#[test]
fn typed_bodies_parse_back() {
    use body::*;
    let bodies = [
        A566Post::Channel(AutomixChannelSet { channel: 8, flow: Some("wbs-test".into()), sensitivity_decibels: Some(-3.5), weight_decibels: Some(6.0), focus: Some(0.75), mute: Some(true), auto: Some(false), group: Some(types::Group::X), duck_decibels: Some(-20.0), buses: Some(BusesSet::All(vec![false, true, true, false])) }),
        A566Post::Channel(AutomixChannelSet { channel: 1, buses: Some(BusesSet::Some([("3".to_string(), true)].into_iter().collect())), ..Default::default() }),
        A566Post::Rack(RackSet { hold: Some(false), bus: Some(2), output_decibels: Some(-12.0), ..Default::default() }),
        A566Post::Rack(RackSet { gated: Some([("A".to_string(), true), ("C".to_string(), false)].into_iter().collect()), gate_off_decibels: Some(-20.0), ..Default::default() }),
        A566Post::Rack(RackSet { hold: Some(true), ..Default::default() }),
    ];
    for body in bodies {
        let value = serde_json::to_value(&body).unwrap();
        assert_eq!(body::parse(value.as_object().unwrap()).as_ref(), Ok(&body), "{value}");
    }
}

/// Checks that `parse` is as loose as `post` was, gives the same errors, and that a bad key changes nothing.
#[test]
fn parse_is_loose_and_whole() {
    use body::*;
    let parse_json = |value: Value| parse(value.as_object().unwrap());
    let Ok(A566Post::Channel(channel_change)) = parse_json(json!({"ch": 2, "mute": 1, "auto": "", "group": " b ", "sens_db": 99, "flow": " wbs-x "})) else { panic!() };
    assert_eq!((channel_change.mute, channel_change.auto, channel_change.group, channel_change.sensitivity_decibels, channel_change.flow.as_deref()), (Some(true), Some(false), Some(types::Group::B), Some(20.0), Some("wbs-x")));
    assert_eq!(parse_json(json!({"ch": 9})), Err("ch must be 1 … 8".into()));
    assert_eq!(parse_json(json!({"ch": 1, "flow": "wbs-a566-bus2"})), Err("HOST cannot take the bucket's own output".into()));
    assert_eq!(parse_json(json!({"ch": 1, "group": "D"})), Err("group must be A, B, C or X".into()));
    assert_eq!(parse_json(json!({"ch": 1, "buses": {"5": true}})), Err("buses {n: bool}: n is 1 … 4".into()));
    assert_eq!(parse_json(json!({"ch": 1, "buses": true})), Err("buses must be [bool ×4] or {n: bool}".into()));
    assert_eq!(parse_json(json!({"bus": 5})), Err("bus must be 1 … 4".into()));
    assert_eq!(parse_json(json!({"out_db": -3})), Err("out_db needs its bus (1 … 4)".into()));
    // Before, HOLD changed and then the missing bus failed: now the body fails whole.
    assert!(parse_json(json!({"hold": false, "out_db": -3})).is_err());
    // GATED by group letter (XTM#132): A … C only; OFF ATTENUATION clamped to −80 … 0.
    assert_eq!(parse_json(json!({"gated": {"X": true}})), Err("gated: the groups are A, B and C".into()));
    let mut gated_rack = Rack::new();
    apply(&mut gated_rack, parse_json(json!({"gated": {" b ": 1}, "gate_off_db": 5})).unwrap());
    assert_eq!((gated_rack.gated, gated_rack.gate_off_decibels), ([false, true, false], 0.0));
    assert_eq!(reply(&gated_rack).gated.get("B"), Some(&true));
    let mut rack_state = Rack::new();
    apply(&mut rack_state, parse_json(json!({"ch": 5, "buses": {"2": "on"}, "group": "x"})).unwrap());
    assert_eq!((rack_state.inputs[4].buses, rack_state.inputs[4].group), ([true, true, false, false], 3), "BUS 2 added, BUS 1 kept");
    apply(&mut rack_state, parse_json(json!({"ch": 5, "buses": [false, false, true]})).unwrap());
    assert_eq!(rack_state.inputs[4].buses, [false, false, true, false]);
    apply(&mut rack_state, parse_json(json!({"hold": 0, "bus": 4, "out_db": 99})).unwrap());
    assert_eq!((rack_state.hold, rack_state.output_decibels[3]), (false, 10.0));
}
