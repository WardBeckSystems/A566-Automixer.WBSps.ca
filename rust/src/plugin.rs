// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin of the A566 rack for the Tap host: the route /api/a566, the devices, the signal path of the four buses
//! and the parameters.
//!
//! Why a separate file: the connection to the host is one job, apart from the rack (lib.rs). lib.rs re-exports `plug`.

use wbs_plugin::reply::loads_object;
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
            "/api/a566" => Some(loads_object(body).and_then(|body_fields| crate::post(&body_fields)).map(|reply| json_reply(&reply))),
            _ => None,
        }
    }
}

/// The application, as it declares itself (wbs_plugin::shape): its name, model, domain and the MXL (Media eXchange Layer) flows it makes.
///
/// Why: the SDP (Session Description Protocol) and the NMOS (Networked Media Open Specifications) senders tag each flow with its app, its domain and the domain's shape.
pub static APP: wbs_plugin::shape::App = wbs_plugin::shape::App { name: "AUTOMIX", model: "D4N", domain: wbs_plugin::shape::Domain::Mixers, flows: &["wbs-a566-bus", "wbs-a566-pilot"] };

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
    let bus = (0..crate::BUSES).find(|&bus_index| crate::bus_flow(bus_index) == flow)?;
    hop_in(&crate::status(), bus)
}

/// Gives the hop of BUS `bus` (0 …) from the state `st` (the GET /api/a566 answer). Why: `hop` reads the live rack,
/// the tests a rack of their own.
fn hop_in(status: &serde_json::Value, bus: usize) -> Option<wbs_plugin::path::Hop> {
    use wbs_plugin::path::Hop;
    let mut hop = Hop::new();
    let mut parts = Vec::new();
    for channel in status["channels"].as_array()? {
        let flow = channel["flow"].as_str().unwrap_or("");
        let mode = if channel["mute"].as_bool().unwrap_or(false) { "off" } else if channel["auto"].as_bool().unwrap_or(true) { "auto" } else { "man" };
        let group = channel["group"].as_str().unwrap_or("A");
        let on = channel["buses"].as_array().and_then(|assigns| assigns.get(bus)).and_then(serde_json::Value::as_bool).unwrap_or(false);
        if flow.is_empty() || mode == "off" || !on {
            continue;
        }
        hop = hop.flow(flow.to_string());
        let name = channel["name"].as_str().unwrap_or("");
        let sens = channel["sens_db"].as_f64().unwrap_or(0.0);
        parts.push(if mode == "man" {
            format!("{name}: SENSITIVITY {sens:+.1} dB, MAN (unity)")
        } else {
            if group == "X" {
                format!("{name}: SENSITIVITY {sens:+.1} dB, DUCKER {:+.1} dB under speech", channel["duck_db"].as_f64().unwrap_or(0.0))
            } else {
                if status["gated"][group].as_bool().unwrap_or(false) {
                    format!("{name}: SENSITIVITY {sens:+.1} dB, AUTO group {group} GATED (OFF {:+.1} dB, ÷√NOM)", status["gate_off_db"].as_f64().unwrap_or(-15.0))
                } else {
                    format!("{name}: SENSITIVITY {sens:+.1} dB, AUTO group {group} weight {:+.1} dB", channel["weight_db"].as_f64().unwrap_or(0.0))
                }
            }
        });
    }
    if parts.is_empty() {
        // No input on the bus: it waits for one by design (idle on the signal map, XTM (Ward-Beck XTM console) #25).
        return Some(hop.step(format!("D4N BUS {}: no input", bus + 1)).idle());
    }
    let out = status["buses"][bus]["out_db"].as_f64().unwrap_or(0.0);
    Some(hop.step(parts.join("; ")).step(format!(
        "Gain-shared (gᵢ = wᵢLᵢ / ΣwL) or gated per group{}, OUTPUT {}, onto D4N BUS {}",
        if status["hold"].as_bool().unwrap_or(true) { ", LAST MIC HOLD" } else { "" },
        if out <= crate::OUT_RANGE[0] { "OFF".to_string() } else { format!("{out:+.1} dB") },
        bus + 1
    )))
}

/// Gives the parameters of the A566 for the registry (wbs_plugin::parameters): each input (a566/<n>/…, its BUS keys
/// a566/<n>/bus/<k>), each bus OUTPUT (a566/bus/<k>/level) and HOLD.
///
/// Why: IS-07, IS-12, the API (Application Programming Interface) card and LOGIC read and set the rack through these parameters.
pub fn params() -> Vec<wbs_plugin::params::Parameter> {
    use wbs_plugin::params::Parameter;
    const MODULE_NAME: &str = "a566";
    const ROUTE: &str = "/api/a566";
    let mut parameters = vec![Parameter::boolean(MODULE_NAME, "a566/hold", "D4N · HOLD").read(ROUTE, "/hold").write(ROUTE, r#"{"hold": $v}"#).on_air()];
    // GATED or SHARING, each group A … C, and the OFF ATTENUATION of a closed microphone (XTM#132)
    for group in &crate::GROUPS[..crate::DUCKER] {
        parameters.push(Parameter::boolean(MODULE_NAME, format!("a566/group/{group}/gated"), format!("D4N GROUP {group} · GATED")).read(ROUTE, format!("/gated/{group}")).write(ROUTE, format!(r#"{{"gated": {{"{group}": $v}}}}"#)).on_air());
    }
    parameters.push(Parameter::number(MODULE_NAME, "a566/gate_off", "D4N · OFF ATTENUATION", crate::GATE_OFF_RANGE[0], crate::GATE_OFF_RANGE[1], "dB", 0.5).read(ROUTE, "/gate_off_db").write(ROUTE, r#"{"gate_off_db": $v}"#));
    for (input_index, name) in crate::NAMES.iter().enumerate() {
        let number = input_index + 1;
        let (path_prefix, label_prefix, status_prefix) = (format!("a566/{number}"), format!("D4N {name}"), format!("/channels/{input_index}"));
        let channel_body = |key: &str| format!(r#"{{"ch": {number}, "{key}": $v}}"#);
        parameters.push(Parameter::number(MODULE_NAME, format!("{path_prefix}/sens"), format!("{label_prefix} · SENSITIVITY"), crate::SENS_RANGE[0], crate::SENS_RANGE[1], "dB", 0.1).read(ROUTE, format!("{status_prefix}/sens_db")).write(ROUTE, channel_body("sens_db")));
        parameters.push(Parameter::number(MODULE_NAME, format!("{path_prefix}/weight"), format!("{label_prefix} · WEIGHT"), crate::WEIGHT_RANGE[0], crate::WEIGHT_RANGE[1], "dB", 0.1).read(ROUTE, format!("{status_prefix}/weight_db")).write(ROUTE, channel_body("weight_db")).on_air());
        parameters.push(Parameter::number(MODULE_NAME, format!("{path_prefix}/focus"), format!("{label_prefix} · FOCUS"), 0.0, 1.0, "", 0.01).read(ROUTE, format!("{status_prefix}/focus")).write(ROUTE, channel_body("focus")));
        parameters.push(Parameter::number(MODULE_NAME, format!("{path_prefix}/duck"), format!("{label_prefix} · DUCK"), crate::DUCK_RANGE[0], crate::DUCK_RANGE[1], "dB", 0.5).read(ROUTE, format!("{status_prefix}/duck_db")).write(ROUTE, channel_body("duck_db")).on_air());
        parameters.push(Parameter::boolean(MODULE_NAME, format!("{path_prefix}/mute"), format!("{label_prefix} · MUTE")).read(ROUTE, format!("{status_prefix}/mute")).write(ROUTE, channel_body("mute")).on_air());
        parameters.push(Parameter::boolean(MODULE_NAME, format!("{path_prefix}/auto"), format!("{label_prefix} · AUTO")).read(ROUTE, format!("{status_prefix}/auto")).write(ROUTE, channel_body("auto")).on_air());
        parameters.push(Parameter::options(MODULE_NAME, format!("{path_prefix}/group"), format!("{label_prefix} · GROUP"), &crate::GROUPS).read(ROUTE, format!("{status_prefix}/group")).write(ROUTE, channel_body("group")).on_air());
        parameters.push(Parameter::text(MODULE_NAME, format!("{path_prefix}/input"), format!("{label_prefix} · INPUT")).read(ROUTE, format!("{status_prefix}/flow")).write(ROUTE, channel_body("flow")).on_air());
        for bus_number in 1..=crate::BUSES {
            parameters.push(Parameter::boolean(MODULE_NAME, format!("{path_prefix}/bus/{bus_number}"), format!("{label_prefix} · BUS {bus_number}")).read(ROUTE, format!("{status_prefix}/buses/{}", bus_number - 1)).write(ROUTE, format!(r#"{{"ch": {number}, "buses": {{"{bus_number}": $v}}}}"#)).on_air());
        }
    }
    for bus_number in 1..=crate::BUSES {
        parameters.push(Parameter::number(MODULE_NAME, format!("a566/bus/{bus_number}/level"), format!("D4N BUS {bus_number} · OUTPUT"), crate::OUT_RANGE[0], crate::OUT_RANGE[1], "dB", 0.1)
            .read(ROUTE, format!("/buses/{}/out_db", bus_number - 1)).write(ROUTE, format!(r#"{{"bus": {bus_number}, "out_db": $v}}"#)).on_air());
    }
    parameters
}

#[cfg(test)]
mod tests {
    /// Each parameter reads a value from the status, and each write body is valid JSON (JavaScript Object Notation).
    #[test]
    fn every_parameter_reads_a_value_and_its_body_parses() {
        let status = crate::status();
        for parameter in super::params() {
            let (_, pointer) = parameter.get.as_ref().unwrap();
            assert!(status.pointer(pointer).is_some(), "{} reads nothing at {pointer}", parameter.path);
            let probe = match &parameter.kind {
                wbs_plugin::params::Kind::Enum(options) => serde_json::json!(options[0]),
                wbs_plugin::params::Kind::Text => serde_json::json!(""),
                _ => serde_json::json!(0),
            };
            parameter.body(&probe).unwrap_or_else(|error| panic!("{error}"));
        }
    }

    /// The path of a BUS follows the inputs put on it and taken off (the SDP contract, host/tests/sdp_paths.rs:
    /// a=x-wbs-path must change with the mix).
    #[test]
    fn the_path_follows_what_is_added_and_taken() {
        use wbs_plugin::path::Input;
        let mut rack_state = crate::Rack::new();
        let set = |rack_state: &mut crate::Rack, body_value: serde_json::Value| crate::apply(rack_state, crate::body::parse(body_value.as_object().unwrap()).unwrap());
        let on = |rack_state: &crate::Rack, bus: usize, flow_id: &str| {
            let hop = super::hop_in(&serde_json::to_value(crate::reply(rack_state)).unwrap(), bus).unwrap();
            (hop.inputs.contains(&Input::Flow(flow_id.into())), format!("{hop:?}"))
        };
        set(&mut rack_state, serde_json::json!({"ch": 2, "flow": "mic-2", "buses": {"2": false}}));
        let (has, description) = on(&rack_state, 1, "mic-2");
        assert!(!has, "input 2 not on BUS 2 yet: {description}");
        // added to BUS 2
        set(&mut rack_state, serde_json::json!({"ch": 2, "buses": {"2": true}}));
        let (has, description) = on(&rack_state, 1, "mic-2");
        assert!(has && description.contains("SENSITIVITY"), "added to BUS 2: {description}");
        // MUTE takes it off the bus, and back
        set(&mut rack_state, serde_json::json!({"ch": 2, "mute": true}));
        assert!(!on(&rack_state, 1, "mic-2").0, "muted: off BUS 2");
        set(&mut rack_state, serde_json::json!({"ch": 2, "mute": false}));
        assert!(on(&rack_state, 1, "mic-2").0, "unmuted: on BUS 2 again");
        // taken from BUS 2
        set(&mut rack_state, serde_json::json!({"ch": 2, "buses": {"2": false}}));
        let (has, description) = on(&rack_state, 1, "mic-2");
        assert!(!has && !description.contains("mic-2"), "taken from BUS 2: {description}");
    }

    #[test]
    fn declares_itself() {
        wbs_plugin::shape::declare(&super::APP);
        let app = wbs_plugin::shape::app_of("wbs-a566-bus2").expect("wbs-a566-bus2 has its app");
        assert_eq!((app.name, app.domain), ("AUTOMIX", wbs_plugin::shape::Domain::Mixers));
    }
}
