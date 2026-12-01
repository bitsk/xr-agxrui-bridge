// SPDX-License-Identifier: GPL-3.0-or-later
use super::{read_record, Rejected, Rejection};
use ag_xrui_schema::{
    compile_for_view, Card, Channel, Command, DataModelDelta, Deixis, Placement, Size, Widget,
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use scene_contract::FieldOfView;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, Write},
    path::Path,
};
use xr_component_ipc::{
    contrast::generated_scheme, AetherTheme, AetherUniformBlock, Client, CognitiveOrbitCard,
    CognitiveOrbitDelta, CognitivePlacement, CognitivePose, CognitiveTransaction, SemanticScene,
};
use xr_protocols::Role;

fn reply(client: &Client, request: &str, kind: &str, timeout: i32) -> Result<Value> {
    let packet = client.recv(timeout)?.context("desktop reply timed out")?;
    let event = packet.message;
    ensure!(
        packet.fds.is_empty(),
        "cognitive reply carried file descriptors"
    );
    ensure!(
        event["request_id"] == request,
        "desktop reply request identity changed"
    );
    if event["type"] == "Error" {
        bail!(
            "{}: {}",
            event["payload"]["code"],
            event["payload"]["message"]
        );
    }
    ensure!(
        event["type"] == kind,
        "expected {kind}, received {}",
        event["type"]
    );
    Ok(event["payload"].clone())
}

fn write_record(output: &mut impl Write, record: impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *output, &record)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn cognitive_view(client: &mut Client) -> Result<FieldOfView> {
    let request = client.send("GetCognitiveView", json!({}), &[])?;
    let fov = reply(client, &request, "CognitiveView", 5000)?
        .as_f64()
        .context("desktop display FOV is not available")?;
    FieldOfView::degrees(fov).map_err(|error| anyhow!(error))
}

fn placements(slots: Vec<Placement>) -> Vec<CognitivePlacement> {
    slots
        .into_iter()
        .map(|slot| {
            let [yaw_deg, pitch_deg, distance_m] = slot.pose.spherical().map(|v| v as f32);
            CognitivePlacement {
                target: slot.target.as_str().to_owned(),
                pose: CognitivePose {
                    yaw_deg,
                    pitch_deg,
                    distance_m,
                },
                width_deg: slot.width_deg as f32,
                start_ms: slot.start_ms,
                visible: slot.visible,
            }
        })
        .collect()
}

fn generated(block: AetherUniformBlock) -> Result<AetherTheme> {
    let mut hash = DefaultHasher::new();
    for channel in block
        .sky
        .iter()
        .flatten()
        .chain(&block.glass)
        .chain(&block.foreground)
        .chain(&block.accent)
        .chain(&block.optics)
    {
        channel.to_bits().hash(&mut hash);
    }
    let color_scheme = generated_scheme(&block).context("compiled Aether palette fails APCA 75")?;
    Ok(AetherTheme::Generated {
        id: format!("aether.generated.{:016x}", hash.finish()),
        block,
        color_scheme,
    })
}

fn upsert_card(client: &mut Client, card: &Card) -> Result<()> {
    let lines = card
        .widgets
        .iter()
        .map(|widget| match widget {
            Widget::Label { text } => Ok(text.clone()),
            Widget::StatusChip { binding } => Ok(card.data_model[binding].clone()),
            Widget::Button { .. } => {
                bail!("the active OrbitCard renderer accepts passive controls")
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let payload = CognitiveOrbitCard {
        surface_id: card.surface_id.as_str().to_owned(),
        compact: matches!(card.size_preset, Size::CompactPill),
        lines,
    };
    let request = client.send("CognitiveOrbitCard", serde_json::to_value(payload)?, &[])?;
    reply(client, &request, "CognitiveOrbitApplied", 5000)?;
    Ok(())
}

fn update_card(client: &mut Client, card: &mut Card, delta: DataModelDelta) -> Result<()> {
    ensure!(
        card.surface_id == delta.surface_id,
        "unknown OrbitCard surface"
    );
    let mut model = card.data_model.clone();
    for patch in &delta.patch {
        let (key, value) = patch.replacement().map_err(|error| anyhow!(error))?;
        *model
            .get_mut(&key)
            .context("patch key is outside the declared data model")? = value.to_owned();
    }
    let updates = card
        .widgets
        .iter()
        .enumerate()
        .filter_map(|(row, widget)| {
            let Widget::StatusChip { binding } = widget else {
                return None;
            };
            (card.data_model[binding] != model[binding]).then(|| (row, model[binding].clone()))
        })
        .collect::<Vec<_>>();
    if !updates.is_empty() {
        let payload = CognitiveOrbitDelta {
            surface_id: delta.surface_id.as_str().to_owned(),
            updates,
        };
        let id = client.send("CognitiveOrbitDelta", serde_json::to_value(payload)?, &[])?;
        reply(client, &id, "CognitiveOrbitApplied", 5000)?;
    }
    card.data_model = model;
    Ok(())
}

fn dispatch(client: &mut Client, command: Command, owned_card: &mut Option<Card>) -> Result<()> {
    let transaction = match command {
        Command::Undo => {
            let id = client.send("SpatialUndo", json!({}), &[])?;
            reply(client, &id, "CognitiveApplied", 5000)?;
            return Ok(());
        }
        Command::Layout(slots) => CognitiveTransaction {
            placements: placements(slots),
            theme: None,
        },
        Command::LayoutWithAether {
            placements: slots,
            preset,
        } => CognitiveTransaction {
            placements: placements(slots),
            theme: Some(AetherTheme::Official { id: preset }),
        },
        Command::Theme {
            block,
            persist_as: None,
            ..
        } => CognitiveTransaction {
            placements: Vec::new(),
            theme: Some(generated(block)?),
        },
        Command::Theme { .. } => bail!("Aether theme persistence requires a theme store"),
        Command::Card(card) => {
            ensure!(
                owned_card.is_none(),
                "the passive OrbitCard slot is occupied"
            );
            upsert_card(client, &card)?;
            *owned_card = Some(card);
            return Ok(());
        }
        Command::DataModelDelta(delta) => {
            return update_card(
                client,
                owned_card.as_mut().context("no open OrbitCard")?,
                delta,
            );
        }
        Command::Ghost(_) => bail!("protected layout preview renderer is unavailable"),
        Command::RequestPhysicalConfirmation(_) => {
            bail!("trusted physical confirmation authority is unavailable")
        }
        Command::Deixis(_) => bail!("scene events require the read-only scene endpoint"),
    };
    let request = client.send(
        "CognitiveTransaction",
        serde_json::to_value(transaction)?,
        &[],
    )?;
    reply(client, &request, "CognitiveApplied", 5000)?;
    Ok(())
}

pub fn run_agent(socket: &Path, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut client = Client::connect_capabilities(
        socket,
        "a2xrui-agent",
        Role::CognitiveAgent,
        &[
            "core.v1",
            "scene.cognitive-transaction.v1",
            "scene.cognitive-widget.v1",
        ],
        &[],
    )?;
    let mut record = Vec::new();
    let mut owned_card = None;
    while read_record(&mut input, &mut record)? {
        let command = compile_for_view(&record, Channel::Agent, || {
            cognitive_view(&mut client).map_err(|error| error.into_boxed_dyn_error() as _)
        });
        match command {
            Ok(command) => match dispatch(&mut client, command, &mut owned_card) {
                Ok(()) => write_record(&mut output, json!({"applied": true}))?,
                Err(error) => write_record(
                    &mut output,
                    Rejected {
                        rejected: Rejection::OperationRejected,
                        reason: format!("{error:#}"),
                    },
                )?,
            },
            Err(error) => write_record(
                &mut output,
                Rejected {
                    rejected: if error.is::<serde_json::Error>() {
                        Rejection::InvalidMessage
                    } else {
                        Rejection::ConstraintViolation
                    },
                    reason: error.to_string(),
                },
            )?,
        }
    }
    Ok(())
}

pub fn run_scene(socket: &Path, mut output: impl Write) -> Result<()> {
    let mut client = Client::connect_capabilities(
        socket,
        "a2xrui-semantic-tap",
        Role::CognitiveAgent,
        &["core.v1", "scene.semantic-tap.v1"],
        &[],
    )?;
    let id = client.send("SubscribeSemanticScene", json!({}), &[])?;
    let initial = reply(&client, &id, "SemanticScene", 5000)?;
    let emit = |output: &mut _, payload: Value| {
        let frame: SemanticScene = serde_json::from_value(payload)?;
        let deixis = Deixis::try_from(frame).map_err(|error| anyhow!(error))?;
        write_record(output, Command::Deixis(deixis))
    };
    emit(&mut output, initial)?;
    loop {
        let Some(packet) = client.recv(-1)? else {
            continue;
        };
        let event = packet.message;
        ensure!(
            packet.fds.is_empty(),
            "semantic tap received file descriptors"
        );
        match event["type"].as_str() {
            Some("SessionEnding") => return Ok(()),
            Some("SemanticScene") if event["request_id"] == "0" => {
                emit(&mut output, event["payload"].clone())?;
            }
            _ => bail!("unexpected semantic tap event: {}", event["type"]),
        }
    }
}
