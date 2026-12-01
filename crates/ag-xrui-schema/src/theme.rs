use serde::{Deserialize, Serialize};
use std::{fs::File, io, path::Path};
use xr_component_ipc::contrast::{apca, luminance};
use xr_component_ipc::AetherColorScheme;
pub use xr_component_ipc::AetherUniformBlock;

#[derive(Debug, Deserialize)]
pub enum ThemeVersion {
    #[serde(rename = "xr-aether/1.0")]
    One,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub schema: ThemeVersion,
    pub name: String,
    sky_field: Sky,
    glass_optics: Glass,
    pub persist_as: Option<super::Id>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sky {
    zenith: Color,
    horizon: Color,
    ground: Color,
    sun_altitude_deg: f32,
    sun_azimuth_deg: f32,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Glass {
    tint: Color,
    alpha: f32,
    foreground: Color,
    accent: Color,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackagedTheme {
    pub schema: ThemeVersion,
    pub id: super::Id,
    pub name: String,
    pub sky_field: PackagedSkyField,
    glass_optics: Glass,
    pub app_bridge: AppBridge,
    pub cover: PackagedImage,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PackagedSkyField {
    Equirectangular(PackagedImage),
    Passthrough,
    Additive,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackagedImage {
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub colour_space: ColourSpace,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColourSpace {
    Srgb,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppBridge {
    pub color_scheme: PortalColorScheme,
    #[serde(default)]
    pub exposure_adaptive: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PortalColorScheme {
    PreferLight,
    PreferDark,
}

impl AppBridge {
    pub fn fixed_color_scheme(&self) -> Option<AetherColorScheme> {
        if self.exposure_adaptive {
            return None;
        }
        Some(match self.color_scheme {
            PortalColorScheme::PreferLight => AetherColorScheme::Light,
            PortalColorScheme::PreferDark => AetherColorScheme::Dark,
        })
    }
}

/// The renderable material of a packaged panorama or optical blend mode.
#[derive(Debug, Serialize)]
pub struct CompiledGlass {
    pub glass: [f32; 4],
    pub foreground: [f32; 4],
    pub accent: [f32; 4],
    pub foreground_min_lc: f64,
    pub accent_min_lc: f64,
    pub inner_shadow_attenuation: f32,
}
/// Agent colours are OKLCH. Bound chroma at authoring time; gamut map to display RGB.
#[derive(Debug, Deserialize, Copy, Clone)]
struct Color([f32; 3]);
impl Color {
    fn linear(self) -> Result<[f32; 3], &'static str> {
        let [l, c, h] = self.0;
        if !(0.0..=1.0).contains(&l) || !(0.0..=0.16).contains(&c) || !(0.0..360.0).contains(&h) {
            return Err("OKLCH outside Lumen lightness, chroma or hue range");
        }
        Ok(linear_rgb(l, c, h))
    }
}
fn linear_rgb(light: f32, chroma: f32, hue: f32) -> [f32; 3] {
    let (s, c) = hue.to_radians().sin_cos();
    let (a, b) = (c * chroma, s * chroma);
    let l = (light + 0.39633778 * a + 0.21580376 * b).powi(3);
    let m = (light - 0.105561346 * a - 0.06385417 * b).powi(3);
    let s = (light - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * l - 3.3077116 * m + 0.23096994 * s,
        -1.268438 * l + 2.6097574 * m - 0.3413194 * s,
        -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s,
    ]
    .map(|x| x.clamp(0.0, 1.0))
}

fn lane([r, g, b]: [f32; 3], a: f32) -> [f32; 4] {
    [r, g, b, a]
}

fn readable(color: Color, bounds: [f64; 2]) -> Result<([f32; 3], f64), &'static str> {
    let requested = color.linear()?;
    let min_lc = |rgb| {
        let y = luminance(rgb);
        apca(y, bounds[0]).max(-apca(y, bounds[1]))
    };
    let requested_lc = min_lc(requested);
    if requested_lc >= 75.0 {
        return Ok((requested, requested_lc));
    }
    let [l, c, h] = color.0;
    // Find the smallest lightness change at fixed hue/chroma on the quantized ramp.
    (0..=256)
        .map(|i| i as f32 / 256.0)
        .filter_map(|v| {
            let rgb = linear_rgb(v, c, h);
            let lc = min_lc(rgb);
            (lc >= 75.0).then_some(((v - l).abs(), rgb, lc))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, rgb, lc)| (rgb, lc))
        .ok_or("no foreground at this hue/chroma clears APCA 75 across the glass")
}

impl Glass {
    fn compile(&self, sky_bounds: [[f32; 3]; 2]) -> Result<CompiledGlass, &'static str> {
        if !(0.0..=1.0).contains(&self.alpha) {
            return Err("glass alpha is outside 0..1");
        }
        let tint = self.tint.linear()?;
        // The sky's channel extrema bound every texel, bilinear/mipmap sample,
        // and linear-light mix. APCA luminance is monotone in each channel.
        let bounds = sky_bounds.map(|sky| {
            luminance(std::array::from_fn(|i| {
                tint[i] * self.alpha + sky[i] * (1.0 - self.alpha)
            }))
        });
        let (foreground, foreground_min_lc) = readable(self.foreground, bounds)?;
        let (accent, accent_min_lc) = readable(self.accent, bounds)?;
        Ok(CompiledGlass {
            glass: lane(tint, self.alpha),
            foreground: lane(foreground, 1.0),
            accent: lane(accent, 1.0),
            foreground_min_lc,
            accent_min_lc,
            inner_shadow_attenuation: 0.0,
        })
    }
}

impl PackagedImage {
    fn validate(&self, size: [u32; 2]) -> Result<(), &'static str> {
        if [self.width, self.height] != size
            || !self.file.ends_with(".png")
            || self.file.contains(['/', '\\', '\0'])
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("invalid packaged PNG path, dimensions, or SHA-256");
        }
        Ok(())
    }
}

impl PackagedTheme {
    /// The panoramic envelope comes from scanning the actual PNG in linear
    /// light. Optical modes have a fixed received or emitted RGB domain.
    pub fn compile(&self, panorama: Option<[[f32; 3]; 2]>) -> Result<CompiledGlass, &'static str> {
        if self.name.trim().is_empty() {
            return Err("invalid packaged theme name");
        }
        self.cover.validate([512, 288])?;
        let bounds = match (&self.sky_field, panorama) {
            (PackagedSkyField::Equirectangular(texture), Some([low, high])) => {
                texture.validate([4096, 2048])?;
                if low
                    .into_iter()
                    .zip(high)
                    .any(|(lo, hi)| !(0.0..=hi).contains(&lo) || !(0.0..=1.0).contains(&hi))
                {
                    return Err("expected an ordered linear RGB envelope within 0..1");
                }
                [low, high]
            }
            (PackagedSkyField::Passthrough, None) => [[0.0; 3], [1.0; 3]],
            (PackagedSkyField::Additive, None) => [[0.0; 3]; 2],
            _ => return Err("only panoramas require a linear RGB texture envelope"),
        };
        self.glass_optics.compile(bounds)
    }
}

/// Read and compile an installed descriptor outside the compositor frame loop.
pub fn compile_installed_theme(
    path: &Path,
    panorama: Option<[[f32; 3]; 2]>,
) -> io::Result<(PackagedTheme, CompiledGlass)> {
    let theme: PackagedTheme = serde_json::from_reader(io::BufReader::new(File::open(path)?))?;
    let material = theme
        .compile(panorama)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok((theme, material))
}

impl Theme {
    pub fn compile(&self) -> Result<AetherUniformBlock, &'static str> {
        let sky = &self.sky_field;
        let g = &self.glass_optics;
        if self.name.trim().is_empty()
            || !(-90.0..=90.0).contains(&sky.sun_altitude_deg)
            || !(0.0..360.0).contains(&sky.sun_azimuth_deg)
        {
            return Err("invalid theme name or solar angle");
        }
        let stops = [
            sky.zenith.linear()?,
            sky.horizon.linear()?,
            sky.ground.linear()?,
        ];
        let extremum = |op: fn(f32, f32) -> f32| {
            std::array::from_fn(|i| op(op(stops[0][i], stops[1][i]), stops[2][i]))
        };
        let glass = g.compile([extremum(f32::min), extremum(f32::max)])?;
        Ok(AetherUniformBlock {
            sky: stops.map(|rgb| lane(rgb, 1.0)),
            glass: glass.glass,
            foreground: glass.foreground,
            accent: glass.accent,
            optics: [
                sky.sun_altitude_deg,
                sky.sun_azimuth_deg,
                0.32,
                glass.inner_shadow_attenuation,
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apca_has_distinct_reference_polarities() {
        assert!((apca(0.0, 1.0) - 106.04).abs() < 0.02);
        assert!((apca(1.0, 0.0) + 107.88).abs() < 0.02);
        assert_eq!(apca(0.3, 0.3), 0.0);
    }
}
