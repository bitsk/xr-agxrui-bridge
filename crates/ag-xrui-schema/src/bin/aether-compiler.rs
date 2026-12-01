use ag_xrui_schema::theme::PackagedTheme;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    theme: PackagedTheme,
    sky_bounds: Option<[[f32; 3]; 2]>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input: Input = serde_json::from_reader(std::io::stdin().lock())?;
    let material = input.theme.compile(input.sky_bounds)?;
    serde_json::to_writer_pretty(std::io::stdout().lock(), &material)?;
    println!();
    Ok(())
}
