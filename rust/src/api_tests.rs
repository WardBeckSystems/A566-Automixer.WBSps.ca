// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The tests of the typed GET /api/a566 reply (types.rs) and POST body (body.rs), XTM.WBSps.ca#22.
//!
//! - `same_json_as_before`: the typed reply gives the same JSON as the `json!` reply before it, so the face does not
//!   change.
//! - `schema_is_current`, `post_schema_is_current`: schema/a566.schema.json and a566-post.schema.json are the schemas
//!   of the reply and the body now. A change to types.rs or body.rs fails them until the files are written again:
//!   `WBS_SCHEMA_BLESS=1 cargo test -p wbs-a566 schema_is_current`, then commit the files and run
//!   `node tools/gen-types.mjs` in the XTM.
//! - `typed_bodies_parse_back`, `parse_is_loose_and_whole`: `parse` reads every key of the schema, as loosely as
//!   before, with the same errors.

use super::*;

/// Gives the reply of rack `r` as the `json!` code gave it before types.rs (kept here word for word).
///
/// Why: `same_json_as_before` compares the typed reply with it.
fn json_before(r: &Rack) -> Value {
    let channels: Vec<Value> = r
        .inputs
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let g = r.mix.gain[k];
            json!({"ch": k + 1, "name": NAMES[k], "flow": s.flow, "label": s.label, "sens_db": s.sens_db, "weight_db": s.weight_db,
                "focus": s.focus, "mute": s.mute, "auto": s.auto, "group": GROUPS[s.group.min(DUCKER)], "duck_db": s.duck_db, "buses": s.buses, "dialog": r.mix.dialog(k), "dbfs": db(s.peak.first().copied().unwrap_or(0.0)),
                "gain_db": if g > 1e-6 { (20.0 * g.log10() * 10.0).round() / 10.0 } else { -120.0 }})
        })
        .collect();
    let group: [usize; INPUTS] = std::array::from_fn(|i| r.inputs[i].group);
    let nom: Map<String, Value> = (0..DUCKER).map(|g| (GROUPS[g].to_string(), json!((r.mix.open_microphones(&group, g) * 10.0).round() / 10.0))).collect();
    let buses: Vec<Value> = (0..BUSES)
        .map(|j| json!({"flow": bus_flow(j), "out_db": r.out_db[j], "dbfs": db(r.out_peak[j].first().copied().unwrap_or(0.0))}))
        .collect();
    // GATED by group and OFF ATTENUATION came after (XTM#132): the face reads them beside NOM.
    let gated: Map<String, Value> = (0..DUCKER).map(|g| (GROUPS[g].to_string(), json!(r.gated[g]))).collect();
    json!({"channels": channels, "hold": r.hold, "nom": nom, "gated": gated, "gate_off_db": r.gate_off_db, "buses": buses, "error": r.error})
}

/// Checks that the typed reply is the same JSON text (keys, order, numbers) as before, for a new rack and a changed one.
#[test]
fn same_json_as_before() {
    let mut r = Rack::new();
    let text = |r: &Rack| (serde_json::to_string(&reply(r)).unwrap(), serde_json::to_string(&json_before(r)).unwrap());
    let (now, before) = text(&r);
    assert_eq!(now, before);
    let s = &mut r.inputs[3];
    s.flow = "wbs-test".into();
    s.label = "TEST".into();
    s.sens_db = 4.5;
    s.focus = 0.25;
    s.mute = true;
    s.group = 3;
    s.buses = [false, true, false, true];
    s.peak = vec![0.5];
    r.mix.gain[3] = 0.5;
    r.inputs[1].group = 1;
    r.hold = false;
    r.out_db[2] = -6.0;
    r.out_peak[2] = vec![0.1];
    r.error = "an error".into();
    let (now, before) = text(&r);
    assert_eq!(now, before);
}

/// Checks that a schema file is `now`, or writes it under `WBS_SCHEMA_BLESS=1`. Why: both schema tests share it.
fn check_schema(file: &str, now: String, test: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema").join(file);
    if std::env::var("WBS_SCHEMA_BLESS").is_ok_and(|v| v == "1") {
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
    let gen = schemars::gen::SchemaSettings::draft07().with(|s| s.option_add_null_type = false).into_generator();
    check_schema("a566-post.schema.json", serde_json::to_string_pretty(&gen.into_root_schema_for::<body::A566Post>()).unwrap() + "\n", "post_schema_is_current");
}

/// Checks that each typed POST body, as JSON, parses back to itself: every key of the schema is read by `parse`.
///
/// Why: `post` applies only what `parse` gives; a key renamed in body.rs but not in `parse` would be dropped.
#[test]
fn typed_bodies_parse_back() {
    use body::*;
    let bodies = [
        A566Post::Ch(AmChSet { ch: 8, flow: Some("wbs-test".into()), sens_db: Some(-3.5), weight_db: Some(6.0), focus: Some(0.75), mute: Some(true), auto: Some(false), group: Some(types::Group::X), duck_db: Some(-20.0), buses: Some(BusesSet::All(vec![false, true, true, false])) }),
        A566Post::Ch(AmChSet { ch: 1, buses: Some(BusesSet::Some([("3".to_string(), true)].into_iter().collect())), ..Default::default() }),
        A566Post::Rack(RackSet { hold: Some(false), bus: Some(2), out_db: Some(-12.0), ..Default::default() }),
        A566Post::Rack(RackSet { gated: Some([("A".to_string(), true), ("C".to_string(), false)].into_iter().collect()), gate_off_db: Some(-20.0), ..Default::default() }),
        A566Post::Rack(RackSet { hold: Some(true), ..Default::default() }),
    ];
    for b in bodies {
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(body::parse(v.as_object().unwrap()).as_ref(), Ok(&b), "{v}");
    }
}

/// Checks that `parse` is as loose as `post` was, gives the same errors, and that a bad key changes nothing.
#[test]
fn parse_is_loose_and_whole() {
    use body::*;
    let p = |v: Value| parse(v.as_object().unwrap());
    let Ok(A566Post::Ch(c)) = p(json!({"ch": 2, "mute": 1, "auto": "", "group": " b ", "sens_db": 99, "flow": " wbs-x "})) else { panic!() };
    assert_eq!((c.mute, c.auto, c.group, c.sens_db, c.flow.as_deref()), (Some(true), Some(false), Some(types::Group::B), Some(20.0), Some("wbs-x")));
    assert_eq!(p(json!({"ch": 9})), Err("ch must be 1 … 8".into()));
    assert_eq!(p(json!({"ch": 1, "flow": "wbs-a566-bus2"})), Err("HOST cannot take the bucket's own output".into()));
    assert_eq!(p(json!({"ch": 1, "group": "D"})), Err("group must be A, B, C or X".into()));
    assert_eq!(p(json!({"ch": 1, "buses": {"5": true}})), Err("buses {n: bool}: n is 1 … 4".into()));
    assert_eq!(p(json!({"ch": 1, "buses": true})), Err("buses must be [bool ×4] or {n: bool}".into()));
    assert_eq!(p(json!({"bus": 5})), Err("bus must be 1 … 4".into()));
    assert_eq!(p(json!({"out_db": -3})), Err("out_db needs its bus (1 … 4)".into()));
    // Before, HOLD changed and then the missing bus failed: now the body fails whole.
    assert!(p(json!({"hold": false, "out_db": -3})).is_err());
    // GATED by group letter (XTM#132): A … C only; OFF ATTENUATION clamped to −80 … 0.
    assert_eq!(p(json!({"gated": {"X": true}})), Err("gated: the groups are A, B and C".into()));
    let mut g = Rack::new();
    apply(&mut g, p(json!({"gated": {" b ": 1}, "gate_off_db": 5})).unwrap());
    assert_eq!((g.gated, g.gate_off_db), ([false, true, false], 0.0));
    assert_eq!(reply(&g).gated.get("B"), Some(&true));
    let mut r = Rack::new();
    apply(&mut r, p(json!({"ch": 5, "buses": {"2": "on"}, "group": "x"})).unwrap());
    assert_eq!((r.inputs[4].buses, r.inputs[4].group), ([true, true, false, false], 3), "BUS 2 added, BUS 1 kept");
    apply(&mut r, p(json!({"ch": 5, "buses": [false, false, true]})).unwrap());
    assert_eq!(r.inputs[4].buses, [false, false, true, false]);
    apply(&mut r, p(json!({"hold": 0, "bus": 4, "out_db": 99})).unwrap());
    assert_eq!((r.hold, r.out_db[3]), (false, 10.0));
}
