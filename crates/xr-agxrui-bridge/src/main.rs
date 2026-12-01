// SPDX-License-Identifier: GPL-3.0-or-later
use anyhow::{bail, Context, Result};
use std::{io, path::PathBuf};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().context("expected agent or scene")?;
    let socket = match args.next() {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(
            std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR unavailable")?,
        )
        .join("xr-desktop/shell.sock"),
    };
    if args.next().is_some() {
        bail!("usage: xr-agxrui-bridge <agent|scene> [desktop-socket]");
    }
    if mode == "agent" {
        xr_agxrui_bridge::run_agent(&socket, io::stdin().lock(), io::stdout().lock())
    } else if mode == "scene" {
        xr_agxrui_bridge::run_scene(&socket, io::stdout().lock())
    } else {
        bail!("usage: xr-agxrui-bridge <agent|scene> [desktop-socket]");
    }
}
