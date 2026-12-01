// SPDX-License-Identifier: GPL-3.0-or-later
use ag_xrui_schema::{compile, Channel, Command, Deixis};
use scene_contract::FieldOfView;
use serde::Serialize;
use std::io::{self, BufRead, Read, Write};

mod runtime;
pub use runtime::{run_agent, run_scene};

const MAX_RECORD: usize = 64 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Rejection {
    InvalidMessage,
    ConstraintViolation,
    OperationRejected,
}

#[derive(Serialize)]
struct Rejected {
    rejected: Rejection,
    reason: String,
}

// Compare against the last published position so cumulative small motions are observable.
fn changed(last: &Deixis, now: &Deixis) -> bool {
    last.focused_target != now.focused_target
        || last.aether_theme != now.aether_theme
        || last.active_workspace != now.active_workspace
        || last.windows != now.windows
        || last.horizontal_fov_deg != now.horizontal_fov_deg
        || last.posture_state != now.posture_state
        || last.ray_targets.len() != now.ray_targets.len()
        || now.ray_targets.iter().any(|hit| {
            let Some(previous) = last
                .ray_targets
                .iter()
                .find(|r| r.pointer_id == hit.pointer_id)
            else {
                return true;
            };
            previous.id != hit.id
                || previous.target_kind != hit.target_kind
                || previous
                    .local_px
                    .iter()
                    .zip(hit.local_px)
                    .any(|(a, b)| a.abs_diff(b) >= 4)
                || (previous.distance_m - hit.distance_m).abs() >= 0.02
        })
}

/// A single direction is fixed by the caller that owns the transport. The compiler
/// emits confirmation requests; there is no operation that issues a Tier 2 grant.
pub fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    source: Channel,
    fov: FieldOfView,
) -> io::Result<()> {
    let mut record = Vec::new();
    let mut published = None;
    while read_record(&mut input, &mut record)? {
        match compile(&record, source, fov) {
            Ok(command) => {
                if let Command::Deixis(frame) = &command {
                    if published.as_ref().is_some_and(|last| !changed(last, frame)) {
                        continue;
                    }
                }
                serde_json::to_writer(&mut output, &command)?;
                if let Command::Deixis(frame) = command {
                    published = Some(frame);
                }
            }
            Err(error) => {
                let rejected = if error.is::<serde_json::Error>() {
                    Rejection::InvalidMessage
                } else {
                    Rejection::ConstraintViolation
                };
                serde_json::to_writer(
                    &mut output,
                    &Rejected {
                        rejected,
                        reason: error.to_string(),
                    },
                )?;
            }
        }
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

fn read_record(input: &mut impl BufRead, record: &mut Vec<u8>) -> io::Result<bool> {
    record.clear();
    let read = input
        .by_ref()
        .take(MAX_RECORD as u64 + 1)
        .read_until(b'\n', record)?;
    if read > MAX_RECORD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "AG-XRUI record exceeds 64 KiB",
        ));
    }
    Ok(read != 0)
}
