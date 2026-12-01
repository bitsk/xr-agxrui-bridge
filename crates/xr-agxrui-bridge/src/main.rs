// SPDX-License-Identifier: GPL-3.0-or-later
use ag_xrui_schema::Channel;
use scene_contract::FieldOfView;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let source = match args.next().as_deref() {
        Some("agent") => Channel::Agent,
        Some("scene") => Channel::SceneTap,
        _ => return Err("expected input direction: agent or scene".into()),
    };
    let fov = FieldOfView::degrees(
        args.next()
            .ok_or("missing horizontal FOV in degrees")?
            .parse()?,
    )?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    xr_agxrui_bridge::serve(
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        source,
        fov,
    )?;
    Ok(())
}
