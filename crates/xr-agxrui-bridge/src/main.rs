// SPDX-License-Identifier: GPL-3.0-or-later
use anyhow::{bail, Context, Result};
use std::{fs::File, io, os::fd::AsFd, path::PathBuf};

mod snapshot;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().context("expected agent, scene or snapshot")?;
    let socket = match args.next() {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(
            std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR unavailable")?,
        )
        .join("xr-desktop/shell.sock"),
    };
    if mode == "snapshot" {
        let surface = args.next().context("expected the semantic surface ID")?;
        let surface = surface
            .into_string()
            .map_err(|_| anyhow::anyhow!("surface ID must be utf-8"))?;
        if args.next().is_some() {
            bail!("usage: xr-agxrui-bridge snapshot desktop-socket surface-id");
        }
        return snapshot::capture(&socket, surface);
    }
    if args.next().is_some() {
        bail!("usage: xr-agxrui-bridge <agent|scene> [desktop-socket]");
    }
    if mode == "agent" {
        let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
        xr_agxrui_bridge::run_agent(&socket, input, io::stdout().lock())
    } else if mode == "scene" {
        xr_agxrui_bridge::run_scene(&socket, io::stdout().lock())
    } else {
        bail!("usage: xr-agxrui-bridge <agent|scene> [desktop-socket]");
    }
}
