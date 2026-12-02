use ag_xrui_schema::{compile, theme::AetherUniformBlock, Channel, Command};
use scene_contract::FieldOfView;
use serde_json::{json, Value};

fn decode(
    kind: &str,
    payload: Value,
    source: Channel,
) -> Result<Command, Box<dyn std::error::Error>> {
    compile(
        &serde_json::to_vec(&json!({"type":format!("AG_XRUI_{kind}"),"payload":payload}))?,
        source,
        FieldOfView::degrees(100.0)?,
    )
}

#[test]
fn layouts_and_previews_share_the_ergonomic_solver() {
    let layout = json!({"template":"cockpit_arc","targets":["editor","files","console"],"pitch_deg":-25,"distance_m":0.6});
    for event in ["LAYOUT_INTENT", "PREVIEW_GHOST"] {
        let slots = match decode(event, layout.clone(), Channel::Agent).unwrap() {
            Command::Layout(s) | Command::Ghost(s) => s,
            _ => panic!("expected placements"),
        };
        assert_eq!(slots[0].pose.spherical(), [0.0, -25.0, 0.6]);
        assert_eq!(slots[2].start_ms, 80);
        for (key, value) in [
            ("pitch_deg", json!(10.001)),
            ("distance_m", json!(0.599)),
            ("quat", json!([0, 0, 0, 1])),
            ("targets", json!(["a", "a", "c"])),
        ] {
            let mut invalid = layout.clone();
            invalid[key] = value;
            assert!(decode(event, invalid, Channel::Agent).is_err());
        }
    }
}

#[test]
fn gate_and_tap_messages_have_no_agent_confirmation_route() {
    let gate = json!({"action":"snapshot","target":"editor"});
    assert!(matches!(
        decode("TRUSTED_GATE", gate.clone(), Channel::Agent),
        Ok(Command::RequestPhysicalConfirmation(_))
    ));
    let mut spoof = gate;
    spoof["approved"] = true.into();
    assert!(decode("TRUSTED_GATE", spoof, Channel::Agent).is_err());
    let tap = json!({"aether_theme":"aether.qingkong","active_workspace":"desk","focused_target":null,"ray_targets":[],"posture_state":"standing"});
    assert!(decode("DEIXIS_FRAME", tap.clone(), Channel::Agent).is_err());
    assert!(matches!(
        decode("DEIXIS_FRAME", tap, Channel::SceneTap),
        Ok(Command::Deixis(_))
    ));
    assert!(matches!(
        decode("UNDO", json!({}), Channel::Agent),
        Ok(Command::Undo)
    ));
    assert!(decode("UNDO", json!({"script":"run"}), Channel::Agent).is_err());
}

#[test]
fn card_blocks_small_buttons_unregistered_material_and_code() {
    let card = json!({"surface_id":"settings","material":"lumen.mist_card","size_preset":"action_sheet","widgets":[{"kind":"spatial_button","label":"Apply","action":"apply","hit_deg":2.2}]});
    assert!(matches!(
        decode("SURFACE_UPSERT", card.clone(), Channel::Agent),
        Ok(Command::Card(_))
    ));
    for (key, val) in [
        ("material", json!("../custom")),
        (
            "widgets",
            json!([{"kind":"spatial_button","label":"Apply","action":"apply","hit_deg":2.19}]),
        ),
        ("script", json!("code")),
    ] {
        let mut invalid = card.clone();
        invalid[key] = val;
        assert!(decode("SURFACE_UPSERT", invalid, Channel::Agent).is_err());
    }
}

#[test]
fn low_contrast_text_is_corrected_on_real_mixed_glass() {
    let mut theme = json!({"schema":"xr-aether/1.0","name":"Mist","sky_field":{"zenith":[0.95,0,0],"horizon":[0.98,0,0],"ground":[0.9,0,0],"sun_altitude_deg":45,"sun_azimuth_deg":5},"glass_optics":{"tint":[0.97,0,0],"alpha":0.68,"foreground":[0.96,0,0],"accent":[0.96,0,0]}});
    let Command::Theme { block, .. } =
        decode("THEME_SYNTHESIZE", theme.clone(), Channel::Agent).unwrap()
    else {
        panic!("expected uniform block")
    };
    assert!(std::mem::size_of::<AetherUniformBlock>() < 256);
    assert_eq!(block.optics[3], 0.0);
    // Independent neutral sRGB -> APCA normal polarity on the darkest actual ray.
    let y = |linear: f32| (1.055 * f64::from(linear).powf(1.0 / 2.4) - 0.055).powf(2.4);
    let bg = y(block.glass[0] * 0.68 + block.sky[2][0] * 0.32);
    for text in [block.foreground, block.accent] {
        let raw = y(text[0]);
        let fg = raw + (0.022 - raw).max(0.0).powf(1.414);
        assert!(100.0 * (1.14 * (bg.powf(0.56) - fg.powf(0.57)) - 0.027) >= 75.0)
    }
    theme["glass_optics"]["inner_shadow"] = 1.into();
    assert!(decode("THEME_SYNTHESIZE", theme, Channel::Agent).is_err());
}

#[test]
fn very_narrow_cockpit_retains_rotation_order_and_displays_one_target() {
    let request = json!({"type":"AG_XRUI_LAYOUT_INTENT","payload":{"template":"cockpit_arc","targets":["editor","files","console"],"pitch_deg":0,"distance_m":1.5}});
    let Command::Layout(slots) = compile(
        &serde_json::to_vec(&request).unwrap(),
        Channel::Agent,
        FieldOfView::degrees(38.).unwrap(),
    )
    .unwrap() else {
        panic!("expected layout");
    };
    assert_eq!(slots.len(), 3);
    assert_eq!(
        slots.iter().map(|s| s.visible).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert!(slots.iter().all(|s| s.pose.spherical() == [0., 0., 1.5]));
}

#[test]
fn declared_numeric_and_boolean_bindings_cannot_change_type_or_range() {
    let Command::Card(mut card) = decode(
        "SURFACE_UPSERT",
        json!({"surface_id":"controls","material":"lumen.mist_card","size_preset":"glance_card",
            "widgets":[
                {"kind":"precision_slider","label":"Volume","binding":"volume","action":"volume","min":0,"max":100,"step":5,"hit_deg":2.2},
                {"kind":"toggle_pill","label":"Mute","binding":"mute","action":"mute","hit_deg":2.2}
            ],"data_model":{"volume":20,"mute":false}}),
        Channel::Agent,
    ).unwrap() else { panic!("expected card") };
    for value in [json!("40"), json!(101), json!(-1)] {
        let original = card.clone();
        let Command::DataModelDelta(delta) = decode(
            "DATA_MODEL_DELTA",
            json!({"surface_id":"controls","patch":[
                {"op":"replace","path":"/data_model/mute","value":true},
                {"op":"replace","path":"/data_model/volume","value":value}
            ]}),
            Channel::Agent,
        )
        .unwrap() else {
            panic!("expected delta")
        };
        assert!(card.apply_delta(delta).is_err());
        assert_eq!(card, original);
    }
    assert!(decode(
        "SURFACE_UPSERT",
        json!({"surface_id":"approval","container":"trusted_gate_card","material":"lumen.mist_card",
            "size_preset":"compact_pill","widgets":[{"kind":"label","text":"Confirm"}]}),
        Channel::Agent,
    )
    .is_err());
}
