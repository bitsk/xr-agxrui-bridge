// SPDX-License-Identifier: GPL-3.0-or-later
use super::{read_record, Rejected, Rejection};
use ag_xrui_schema::{compile_for_view, Channel, Command, Deixis, Placement};
use anyhow::{anyhow, bail, ensure, Context, Result};
use scene_contract::FieldOfView;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufReader, Read, Write},
    os::fd::AsFd,
    path::Path,
    time::{Duration, Instant},
};
use xr_component_ipc::{
    contrast::generated_scheme, AetherTheme, AetherUniformBlock, Client, CognitivePlacement,
    CognitivePose, CognitiveTransaction, SemanticScene, WidgetAction,
};
use xr_protocols::Role;

fn publish_agent_event(event: &Value, output: &mut impl Write) -> Result<bool> {
    if matches!(
        event["type"].as_str(),
        Some("TrustedSnapshotApproved" | "TrustedSnapshotCancelled")
    ) {
        ensure!(event["request_id"] == "0", "unexpected gate reply");
        let approved = event["type"] == "TrustedSnapshotApproved";
        write_record(
            output,
            json!({"event":"snapshot_decision","approved":approved}),
        )?;
        return Ok(true);
    }
    if event["type"] != "CognitiveWidgetAction" {
        return Ok(false);
    }
    ensure!(
        event["request_id"] == "0",
        "widget action arrived as a reply"
    );
    let action: WidgetAction = serde_json::from_value(event["payload"].clone())?;
    write_record(output, json!({"event":"widget_action","payload":action}))?;
    Ok(true)
}

fn reply(
    client: &Client,
    request: &str,
    kind: &str,
    timeout: i32,
    output: &mut impl Write,
) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_millis(timeout as u64);
    loop {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        ensure!(remaining > 0, "desktop reply timed out");
        let packet = client
            .recv(remaining as i32)?
            .context("desktop reply timed out")?;
        ensure!(
            packet.fds.is_empty(),
            "cognitive reply carried file descriptors"
        );
        let event = packet.message;
        if publish_agent_event(&event, output)? {
            continue;
        }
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
        return Ok(event["payload"].clone());
    }
}

fn write_record(output: &mut impl Write, record: impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *output, &record)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn cognitive_view(client: &mut Client, output: &mut impl Write) -> Result<FieldOfView> {
    let request = client.send("GetCognitiveView", json!({}), &[])?;
    let fov = reply(client, &request, "CognitiveView", 5000, output)?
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

fn dispatch(client: &mut Client, command: Command, output: &mut impl Write) -> Result<()> {
    let transaction = match command {
        Command::Undo => {
            let id = client.send("SpatialUndo", json!({}), &[])?;
            reply(client, &id, "CognitiveApplied", 5000, output)?;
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
            let id = client.send("CognitiveWidgetSurface", serde_json::to_value(card)?, &[])?;
            reply(client, &id, "CognitiveWidgetApplied", 5000, output)?;
            return Ok(());
        }
        Command::DataModelDelta(delta) => {
            let id = client.send("CognitiveWidgetDelta", serde_json::to_value(delta)?, &[])?;
            reply(client, &id, "CognitiveWidgetApplied", 5000, output)?;
            return Ok(());
        }
        Command::Ghost(slots) => {
            let id = client.send(
                "CognitiveGhost",
                serde_json::to_value(placements(slots))?,
                &[],
            )?;
            reply(client, &id, "CognitiveWidgetApplied", 5000, output)?;
            return Ok(());
        }
        Command::Companion(presence) => {
            use ag_xrui_schema::CompanionIntent;
            let payload = match presence {
                CompanionIntent::Deictic { target } => {
                    let (generation, surface) = target
                        .as_str()
                        .strip_prefix("surface-")
                        .and_then(|id| id.split_once('.'))
                        .context("invalid semantic target")?;
                    json!({"state":"deictic","surface_id":surface,"window_server_generation":generation})
                }
                other => serde_json::to_value(other)?,
            };
            let id = client.send("CompanionPresence", payload, &[])?;
            reply(client, &id, "CompanionApplied", 5000, output)?;
            return Ok(());
        }
        Command::RequestPhysicalConfirmation(intent)
            if matches!(intent.action, ag_xrui_schema::SensitiveAction::Snapshot) =>
        {
            let id = client.send(
                "TrustedSnapshotRequest",
                json!({"surface_id":intent.target}),
                &[],
            )?;
            reply(client, &id, "TrustedSnapshotPending", 5000, output)?;
            return Ok(());
        }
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
    reply(client, &request, "CognitiveApplied", 5000, output)?;
    Ok(())
}

pub fn run_agent(socket: &Path, input: impl Read + AsFd, mut output: impl Write) -> Result<()> {
    let mut client = Client::connect_capabilities(
        socket,
        &format!("a2xrui-agent-{}", std::process::id()),
        Role::CognitiveAgent,
        &[
            "core.v1",
            "scene.cognitive-transaction.v1",
            "scene.cognitive-widget.v1",
            "companion.v1",
            "trusted-snapshot.v1",
        ],
        &[],
    )?;
    let mut input = BufReader::new(input);
    let mut record = Vec::new();
    loop {
        if input.buffer().is_empty() {
            use std::os::fd::AsRawFd;
            let mut poll = [
                libc::pollfd {
                    fd: input.get_ref().as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: client.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            if unsafe { libc::poll(poll.as_mut_ptr(), poll.len() as libc::nfds_t, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error.into());
            }
            if poll[1].revents != 0 {
                let packet = client
                    .recv(0)?
                    .context("desktop closed the cognitive widget stream")?;
                ensure!(
                    packet.fds.is_empty(),
                    "widget event carried file descriptors"
                );
                ensure!(
                    publish_agent_event(&packet.message, &mut output)?,
                    "unexpected unsolicited desktop event"
                );
            }
            if poll[0].revents == 0 {
                continue;
            }
        }
        if !read_record(&mut input, &mut record)? {
            break;
        }
        let command = compile_for_view(&record, Channel::Agent, || {
            cognitive_view(&mut client, &mut output)
                .map_err(|error| error.into_boxed_dyn_error() as _)
        });
        match command {
            Ok(command) => match dispatch(&mut client, command, &mut output) {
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
        &format!("a2xrui-semantic-tap-{}", std::process::id()),
        Role::CognitiveAgent,
        &["core.v1", "scene.semantic-tap.v1"],
        &[],
    )?;
    let id = client.send("SubscribeSemanticScene", json!({}), &[])?;
    let initial = reply(&client, &id, "SemanticScene", 5000, &mut output)?;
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
