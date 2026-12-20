// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin of the A566 rack for the Tap host: the route /api/a566, the devices, the signal path of the four buses
//! and the parameters.
//!
//! Why a separate file: the connection to the host is one job, apart from the rack (lib.rs). lib.rs re-exports `plug`.

use wbs_plugin::reply::loads_obj;
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The A566 plugin. Why: the host calls a `Plugin` for its routes and its devices.
struct A566Plugin;

impl Plugin for A566Plugin {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "a566"
    }

    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }

    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
        match path {
            "/api/a566" => Some(Ok(json_reply(&crate::status()))),
            _ => None,
        }
    }

    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        match path {
            "/api/a566" => Some(loads_obj(body).and_then(|d| crate::post(&d)).map(|v| json_reply(&v))),
            _ => None,
        }
    }
}

/// The application, as it declares itself (wbs_plugin::shape): its name, model, domain and the MXL flows it makes.
///
/// Why: the SDP and the NMOS senders tag each flow with its app, its domain and the domain's shape.
pub static APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "AUTOMIX", model: "A566", domain: wbs_plugin::shape::Domain::Mixers, flows: &["wbs-a566-bus"] };

/// Plugs the automatic mixer into the host: the route, the signal path, the parameters and the start.
///
/// Why: the host calls it once when the Tap starts.
pub fn plug() {
    wbs_plugin::shape::declare(&APP);
    wbs_plugin::register(&A566Plugin);
    wbs_plugin::path::provide(hop);
    wbs_plugin::params::declare(params());
    // The rack receives and transmits when the MXL engine is up (3 s after the start).
    wbs_plugin::spawn_named("a566-start", || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        crate::start();
    });
}

/// Gives the signal path of an A566 BUS (wbs_plugin::path): each input on the bus, with its group and weight.
///
/// Why: the signal path view shows where the audio of a flow comes from.
fn hop(flow: &str) -> Option<wbs_plugin::path::Hop> {
    let bus = (0..crate::BUSES).find(|&j| crate::bus_flow(j) == flow)?;
    hop_in(&crate::status(), bus)
}

/// Gives the hop of BUS `bus` (0 …) from the state `st` (the GET /api/a566 answer). Why: `hop` reads the live rack,
/// the tests a rack of their own.
fn hop_in(st: &serde_json::Value, bus: usize) -> Option<wbs_plugin::path::Hop> {
    use wbs_plugin::path::Hop;
    let mut h = Hop::new();
    let mut parts = Vec::new();
    for c in st["channels"].as_array()? {
        let f = c["flow"].as_str().unwrap_or("");
        let mode = if c["mute"].as_bool().unwrap_or(false) { "off" } else if c["auto"].as_bool().unwrap_or(true) { "auto" } else { "man" };
        let group = c["group"].as_str().unwrap_or("A");
        let on = c["buses"].as_array().and_then(|a| a.get(bus)).and_then(serde_json::Value::as_bool).unwrap_or(false);
        if f.is_empty() || mode == "off" || !on {
            continue;
        }
        h = h.flow(f.to_string());
        let name = c["name"].as_str().unwrap_or("");
        let sens = c["sens_db"].as_f64().unwrap_or(0.0);
        parts.push(if mode == "man" {
            format!("{name}: SENSITIVITY {sens:+.1} dB, MAN (unity)")
        } else {
            if group == "X" {
                format!("{name}: SENSITIVITY {sens:+.1} dB, DUCKER {:+.1} dB under speech", c["duck_db"].as_f64().unwrap_or(0.0))
            } else {
                if st["gated"][group].as_bool().unwrap_or(false) {
                    format!("{name}: SENSITIVITY {sens:+.1} dB, AUTO group {group} GATED (OFF {:+.1} dB, ÷√NOM)", st["gate_off_db"].as_f64().unwrap_or(-15.0))
                } else {
                    format!("{name}: SENSITIVITY {sens:+.1} dB, AUTO group {group} weight {:+.1} dB", c["weight_db"].as_f64().unwrap_or(0.0))
                }
            }
        });
    }
    if parts.is_empty() {
        // No input on the bus: it waits for one by design (idle on the signal map, XTM #25).
        return Some(h.step(format!("A566 BUS {}: no input", bus + 1)).idle());
    }
    let out = st["buses"][bus]["out_db"].as_f64().unwrap_or(0.0);
    Some(h.step(parts.join("; ")).step(format!(
        "Gain-shared (gᵢ = wᵢLᵢ / ΣwL) or gated per group{}, OUTPUT {}, onto A566 BUS {}",
        if st["hold"].as_bool().unwrap_or(true) { ", LAST MIC HOLD" } else { "" },
        if out <= crate::OUT_RANGE[0] { "OFF".to_string() } else { format!("{out:+.1} dB") },
        bus + 1
    )))
}

/// Gives the parameters of the A566 for the registry (wbs_plugin::params): each input (a566/<n>/…, its BUS keys
/// a566/<n>/bus/<k>), each bus OUTPUT (a566/bus/<k>/level) and HOLD.
///
/// Why: IS-07, IS-12, the API card and LOGIC read and set the rack through these parameters.
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "a566";
    const A: &str = "/api/a566";
    let mut v = vec![Param::boolean(M, "a566/hold", "A566 · HOLD").read(A, "/hold").write(A, r#"{"hold": $v}"#).on_air()];
    // GATED or SHARING, each group A … C, and the OFF ATTENUATION of a closed mic (XTM#132)
    for g in &crate::GROUPS[..crate::DUCKER] {
        v.push(Param::boolean(M, format!("a566/group/{g}/gated"), format!("A566 GROUP {g} · GATED")).read(A, format!("/gated/{g}")).write(A, format!(r#"{{"gated": {{"{g}": $v}}}}"#)).on_air());
    }
    v.push(Param::number(M, "a566/gate_off", "A566 · OFF ATTENUATION", crate::GATE_OFF_RANGE[0], crate::GATE_OFF_RANGE[1], "dB", 0.5).read(A, "/gate_off_db").write(A, r#"{"gate_off_db": $v}"#));
    for (i, name) in crate::NAMES.iter().enumerate() {
        let n = i + 1;
        let (p, l, r) = (format!("a566/{n}"), format!("A566 {name}"), format!("/channels/{i}"));
        let ch = |key: &str| format!(r#"{{"ch": {n}, "{key}": $v}}"#);
        v.push(Param::number(M, format!("{p}/sens"), format!("{l} · SENSITIVITY"), crate::SENS_RANGE[0], crate::SENS_RANGE[1], "dB", 0.1).read(A, format!("{r}/sens_db")).write(A, ch("sens_db")));
        v.push(Param::number(M, format!("{p}/weight"), format!("{l} · WEIGHT"), crate::WEIGHT_RANGE[0], crate::WEIGHT_RANGE[1], "dB", 0.1).read(A, format!("{r}/weight_db")).write(A, ch("weight_db")).on_air());
        v.push(Param::number(M, format!("{p}/focus"), format!("{l} · FOCUS"), 0.0, 1.0, "", 0.01).read(A, format!("{r}/focus")).write(A, ch("focus")));
        v.push(Param::number(M, format!("{p}/duck"), format!("{l} · DUCK"), crate::DUCK_RANGE[0], crate::DUCK_RANGE[1], "dB", 0.5).read(A, format!("{r}/duck_db")).write(A, ch("duck_db")).on_air());
        v.push(Param::boolean(M, format!("{p}/mute"), format!("{l} · MUTE")).read(A, format!("{r}/mute")).write(A, ch("mute")).on_air());
        v.push(Param::boolean(M, format!("{p}/auto"), format!("{l} · AUTO")).read(A, format!("{r}/auto")).write(A, ch("auto")).on_air());
        v.push(Param::options(M, format!("{p}/group"), format!("{l} · GROUP"), &crate::GROUPS).read(A, format!("{r}/group")).write(A, ch("group")).on_air());
        v.push(Param::text(M, format!("{p}/input"), format!("{l} · INPUT")).read(A, format!("{r}/flow")).write(A, ch("flow")).on_air());
        for k in 1..=crate::BUSES {
            v.push(Param::boolean(M, format!("{p}/bus/{k}"), format!("{l} · BUS {k}")).read(A, format!("{r}/buses/{}", k - 1)).write(A, format!(r#"{{"ch": {n}, "buses": {{"{k}": $v}}}}"#)).on_air());
        }
    }
    for k in 1..=crate::BUSES {
        v.push(Param::number(M, format!("a566/bus/{k}/level"), format!("A566 BUS {k} · OUTPUT"), crate::OUT_RANGE[0], crate::OUT_RANGE[1], "dB", 0.1)
            .read(A, format!("/buses/{}/out_db", k - 1)).write(A, format!(r#"{{"bus": {k}, "out_db": $v}}"#)).on_air());
    }
    v
}

#[cfg(test)]
mod tests {
    /// Each parameter reads a value from the status, and each write body is valid JSON.
    #[test]
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let st = crate::status();
        for p in super::params() {
            let (_, ptr) = p.get.as_ref().unwrap();
            assert!(st.pointer(ptr).is_some(), "{} reads nothing at {ptr}", p.path);
            let probe = match &p.kind {
                wbs_plugin::params::Kind::Enum(o) => serde_json::json!(o[0]),
                wbs_plugin::params::Kind::Text => serde_json::json!(""),
                _ => serde_json::json!(0),
            };
            p.body(&probe).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// The path of a BUS follows the inputs put on it and taken off (the SDP contract, host/tests/sdp_paths.rs:
    /// a=x-wbs-path must change with the mix).
    #[test]
    fn the_path_follows_what_is_added_and_taken() {
        use wbs_plugin::path::Input;
        let mut r = crate::Rack::new();
        let set = |r: &mut crate::Rack, v: serde_json::Value| crate::apply(r, crate::body::parse(v.as_object().unwrap()).unwrap());
        let on = |r: &crate::Rack, bus: usize, src: &str| {
            let h = super::hop_in(&serde_json::to_value(crate::reply(r)).unwrap(), bus).unwrap();
            (h.inputs.contains(&Input::Flow(src.into())), format!("{h:?}"))
        };
        set(&mut r, serde_json::json!({"ch": 2, "flow": "mic-2", "buses": {"2": false}}));
        let (has, w) = on(&r, 1, "mic-2");
        assert!(!has, "input 2 not on BUS 2 yet: {w}");
        // added to BUS 2
        set(&mut r, serde_json::json!({"ch": 2, "buses": {"2": true}}));
        let (has, w) = on(&r, 1, "mic-2");
        assert!(has && w.contains("SENSITIVITY"), "added to BUS 2: {w}");
        // MUTE takes it off the bus, and back
        set(&mut r, serde_json::json!({"ch": 2, "mute": true}));
        assert!(!on(&r, 1, "mic-2").0, "muted: off BUS 2");
        set(&mut r, serde_json::json!({"ch": 2, "mute": false}));
        assert!(on(&r, 1, "mic-2").0, "unmuted: on BUS 2 again");
        // taken from BUS 2
        set(&mut r, serde_json::json!({"ch": 2, "buses": {"2": false}}));
        let (has, w) = on(&r, 1, "mic-2");
        assert!(!has && !w.contains("mic-2"), "taken from BUS 2: {w}");
    }

    #[test]
    fn declares_itself() {
        wbs_plugin::shape::declare(&super::APP);
        let a = wbs_plugin::shape::app_of("wbs-a566-bus2").expect("wbs-a566-bus2 has its app");
        assert_eq!((a.name, a.domain), ("AUTOMIX", wbs_plugin::shape::Domain::Mixers));
    }
}
