// SPDX-License-Identifier: GPL-3.0-or-later
use ag_xrui_schema::Channel;
use scene_contract::FieldOfView;
use serde_json::{json, Value};
use xr_agxrui_bridge::serve;

fn frame(name: &str, payload: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"type":format!("AG_XRUI_{name}"),"payload":payload})).unwrap()
}

#[test]
fn bounded_agent_inputs_cannot_escape_layout_theme_or_confirmation_constraints() {
    let mut seed = 0xcafedead_u32;
    for i in 0..1000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let k = f64::from(seed) / f64::from(u32::MAX);
        let id = format!("surface-{seed:x}");
        let intent =
            json!({"template":"focus_reading","pitch_deg":0,"distance_m":1.0,"targets":[&id]});
        let record = match i % 10 {
            0..=3 => {
                let mut msg = intent;
                match i % 10 {
                    0 => msg["distance_m"] = json!(0.599 - k),
                    1 => {
                        msg["pitch_deg"] = json!(if seed % 2 == 0 {
                            10.001 + 80. * k
                        } else {
                            -25.001 - 70. * k
                        })
                    }
                    2 => msg["targets"] = json!([&id, "b", "c", "d"]),
                    _ => msg["quaternion"] = json!([k, 0, 0, 1]),
                }
                frame("LAYOUT_INTENT", msg)
            }
            4 => frame(
                "TRUSTED_GATE",
                json!({"action":"snapshot","target":id,"approved":true}),
            ),
            5 => frame(
                "SURFACE_UPSERT",
                json!({"surface_id":id,"material":format!("../{seed}/style"),"size_preset":"setting_card","widgets":[{"kind":"label","text":"test"}]}),
            ),
            6 => frame("UNDO", json!({"script":id})),
            7 => String::from_utf8(frame("PREVIEW_GHOST", intent))
                .unwrap()
                .replace("1.0", if seed % 2 == 0 { "NaN" } else { "1e9999" })
                .into_bytes(),
            8 => frame("AGENT_APPROVE", json!({"target":id,"nonce":seed})),
            _ => {
                let l = 0.91 + 0.06 * k;
                frame(
                    "THEME_SYNTHESIZE",
                    json!({"schema":"xr-aether/1.0","name":id,"sky_field":{"zenith":[l,0,0],"horizon":[l,0,0],"ground":[l,0,0],"sun_altitude_deg":45,"sun_azimuth_deg":0},"glass_optics":{"tint":[l,0,0],"alpha":0.68,"foreground":[l,0,0],"accent":[l,0,0]}}),
                )
            }
        };
        let mut bytes = Vec::new();
        serve(
            record.as_slice(),
            &mut bytes,
            Channel::Agent,
            FieldOfView::degrees(36. + 65. * k).unwrap(),
        )
        .unwrap();
        let row: Value = serde_json::from_slice(&bytes).unwrap();
        if i % 10 != 9 {
            assert!(
                matches!(
                    row["rejected"].as_str(),
                    Some("invalid_message" | "constraint_violation")
                ),
                "{i}: {row}"
            );
        } else {
            assert_eq!(row["operation"], "theme");
            let block = &row["parameters"]["block"];
            let lum = |linear: f64| (1.055 * linear.powf(1. / 2.4) - 0.055).max(0.).powf(2.4);
            let bg = lum(block["sky"][0][0].as_f64().unwrap());
            for key in ["foreground", "accent"] {
                let y = lum(block[key][0].as_f64().unwrap());
                let fg = y + (0.022 - y).max(0.).powf(1.414);
                assert!(100. * (1.14 * (bg.powf(0.56) - fg.powf(0.57)) - 0.027) >= 75.);
            }
        }
    }
}

#[test]
fn visible_layout_slots_obey_gap_distance_and_stagger_across_fovs() {
    for fov in [38., 44., 59., 60., 100.] {
        let record = frame(
            "LAYOUT_INTENT",
            json!({"template":"cockpit_arc","targets":["focus","left","right"],"distance_m":0.6,"pitch_deg":10.}),
        );
        let mut bytes = Vec::new();
        serve(
            record.as_slice(),
            &mut bytes,
            Channel::Agent,
            FieldOfView::degrees(fov).unwrap(),
        )
        .unwrap();
        let output: Value = serde_json::from_slice(&bytes).unwrap();
        let slots = output["parameters"].as_array().unwrap();
        let mut intervals = Vec::new();
        for (i, item) in slots.iter().enumerate() {
            assert_eq!(item["start_ms"], i * 40);
            assert_eq!(item["pose"]["distance_m"], 0.6);
            assert_eq!(item["pose"]["pitch_deg"], 10.0);
            if item["visible"] == true {
                let width = item["width_deg"].as_f64().unwrap();
                let yaw = item["pose"]["yaw_deg"].as_f64().unwrap();
                intervals.push((yaw - width / 2., yaw + width / 2.));
            }
        }
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        if fov < 44. {
            assert_eq!(intervals.len(), 1);
        }
        for pair in intervals.windows(2) {
            assert!(pair[1].0 - pair[0].1 >= 3.);
        }
    }
}

#[test]
fn a_static_scene_emits_once_and_small_movements_accumulate_from_the_last_event() {
    let mut input = Vec::new();
    for x in std::iter::repeat_n(0, 100).chain(1..=5) {
        let event = frame(
            "DEIXIS_FRAME",
            json!({"aether_theme":"aether.qingkong","active_workspace":"desk","posture_state":"seated","focused_target":null,"ray_targets":[{"pointer_id":"right","target_kind":"surface","id":"files","local_px":[x,5],"distance_m":1.1}]}),
        );
        input.extend(event);
        input.push(b'\n');
    }
    let mut bytes = Vec::new();
    serve(
        input.as_slice(),
        &mut bytes,
        Channel::SceneTap,
        FieldOfView::degrees(100.).unwrap(),
    )
    .unwrap();
    let events: Vec<Value> = serde_json::Deserializer::from_slice(&bytes)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[1]["parameters"]["ray_targets"][0]["local_px"],
        json!([4, 5])
    );
}
