// SPDX-License-Identifier: GPL-3.0-or-later
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    fs::File,
    io,
    os::fd::AsFd,
    path::Path,
    time::{Duration, Instant},
};
use xr_component_ipc::{
    Client, Packet, SeqPacket, TrustedSnapshotApproval, TrustedSnapshotPending,
    TrustedSnapshotRequest, TrustedSnapshotResult,
};
use xr_protocols::Role;

pub fn capture(socket: &Path, surface_id: String) -> Result<()> {
    let output = SeqPacket::from_connected_fd(io::stdout().as_fd().try_clone_to_owned()?)
        .context("trusted snapshot stdout must be an inherited, connected seqpacket")?;
    let mut client = Client::connect_capabilities(
        socket,
        "a2xrui-trusted-snapshot",
        Role::CognitiveAgent,
        &["core.v1", "trusted-snapshot.v1"],
        &[],
    )?;
    let request = client.send(
        "TrustedSnapshotRequest",
        serde_json::to_value(TrustedSnapshotRequest { surface_id })?,
        &[],
    )?;
    let mut pending = wait(&client, &request, "TrustedSnapshotPending", 5000)?;
    let pending: TrustedSnapshotPending =
        serde_json::from_value(pending.message["payload"].take())?;
    let mut approved = wait(&client, "0", "TrustedSnapshotApproved", 21000)?;
    let approved: TrustedSnapshotApproval =
        serde_json::from_value(approved.message["payload"].take())?;
    ensure!(
        approved.operation_sha256 == pending.operation_sha256,
        "approval digest mismatch"
    );
    let request = client.send(
        "TrustedSnapshotCollect",
        serde_json::to_value(approved)?,
        &[],
    )?;
    let mut result = wait(&client, &request, "TrustedSnapshotResult", 5000)?;
    let payload: TrustedSnapshotResult = serde_json::from_value(result.message["payload"].take())?;
    ensure!(
        payload.operation_sha256 == pending.operation_sha256,
        "snapshot digest mismatch"
    );
    let file = File::from(result.fds.remove(0));
    payload.verify_file(&file)?;
    output.send_fds_nowait(&serde_json::to_value(payload)?, &[file.as_fd()])
}

fn wait(client: &Client, request: &str, kind: &str, timeout_ms: i32) -> Result<Packet> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .context("trusted snapshot timed out")?;
        let packet = client
            .recv(remaining.as_millis().max(1) as i32)?
            .context("trusted snapshot timed out")?;
        let message = &packet.message;
        if message["request_id"] != request {
            continue;
        }
        match message["type"].as_str() {
            Some("Error" | "TrustedSnapshotCancelled") => {
                bail!("window snapshot declined: {}", message["payload"])
            }
            Some(reply) if reply == kind => {
                ensure!(
                    packet.fds.len() == usize::from(kind == "TrustedSnapshotResult"),
                    "wrong descriptor count for trusted snapshot"
                );
                return Ok(packet);
            }
            _ if message["type"] == Value::String("SessionEnding".into()) => {
                bail!("desktop session ended")
            }
            _ => {}
        }
    }
}
