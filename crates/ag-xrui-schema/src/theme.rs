use serde::Deserialize;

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

fn luminance(rgb: [f32; 3]) -> f64 {
    let [r, g, b] = rgb.map(|linear| {
        let x = f64::from(linear);
        let srgb = if x <= 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        srgb.powf(2.4)
    });
    0.2126729 * r + 0.7151522 * g + 0.0721750 * b
}
/// Signed APCA 0.0.98G (SA98G); negative values mean light text on a dark surface.
fn apca(text: f64, background: f64) -> f64 {
    let soften = |y: f64| y + (0.022 - y).max(0.0).powf(1.414);
    let (t, b) = (soften(text), soften(background));
    if (t - b).abs() < 0.0005 {
        return 0.0;
    }
    if b > t {
        let s = 1.14 * (b.powf(0.56) - t.powf(0.57));
        if s < 0.1 {
            0.0
        } else {
            100.0 * (s - 0.027)
        }
    } else {
        let s = 1.14 * (b.powf(0.65) - t.powf(0.62));
        if s > -0.1 {
            0.0
        } else {
            100.0 * (s + 0.027)
        }
    }
}
/// Linear RGB, std140 vec4 lanes. The sky interpolates the three stops in linear
/// light. The solar angles orient the gradient; there is no additive sun hotspot.
#[repr(C, align(16))]
#[derive(Debug, serde::Serialize)]
pub struct AetherUniformBlock {
    pub sky: [[f32; 4]; 3],
    pub glass: [f32; 4],
    pub foreground: [f32; 4],
    pub accent: [f32; 4],
    /// Sun altitude, azimuth, single edge reflectance, inner shadow attenuation.
    pub optics: [f32; 4],
}
fn lane([r, g, b]: [f32; 3], a: f32) -> [f32; 4] {
    [r, g, b, a]
}

fn readable(color: Color, bounds: [f64; 2]) -> Result<[f32; 3], &'static str> {
    let requested = color.linear()?;
    let passes = |rgb| {
        let y = luminance(rgb);
        apca(y, bounds[0]) >= 75.0 || apca(y, bounds[1]) <= -75.0
    };
    if passes(requested) {
        return Ok(requested);
    }
    let [l, c, h] = color.0;
    // Find the smallest lightness change at fixed hue/chroma on the quantized ramp.
    (0..=256)
        .map(|i| i as f32 / 256.0)
        .filter_map(|v| {
            let rgb = linear_rgb(v, c, h);
            passes(rgb).then_some(((v - l).abs(), rgb))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, rgb)| rgb)
        .ok_or("no foreground at this hue/chroma clears APCA 75 across the glass")
}
impl Theme {
    pub fn compile(&self) -> Result<AetherUniformBlock, &'static str> {
        let sky = &self.sky_field;
        let g = &self.glass_optics;
        if self.name.trim().is_empty()
            || !(-90.0..=90.0).contains(&sky.sun_altitude_deg)
            || !(0.0..360.0).contains(&sky.sun_azimuth_deg)
            || !(0.0..=1.0).contains(&g.alpha)
        {
            return Err("invalid theme name, solar angle or glass alpha");
        }
        let stops = [
            sky.zenith.linear()?,
            sky.horizon.linear()?,
            sky.ground.linear()?,
        ];
        let tint = g.tint.linear()?;
        // Every linear-light sky mix lies in this RGB box. APCA luminance is
        // channel-monotone, so both polarity tests bound even intermediate rays.
        let extremum = |op: fn(f32, f32) -> f32| {
            std::array::from_fn(|i| {
                let sky = op(op(stops[0][i], stops[1][i]), stops[2][i]);
                tint[i] * g.alpha + sky * (1.0 - g.alpha)
            })
        };
        let bounds = [luminance(extremum(f32::min)), luminance(extremum(f32::max))];
        Ok(AetherUniformBlock {
            sky: stops.map(|rgb| lane(rgb, 1.0)),
            glass: lane(tint, g.alpha),
            foreground: lane(readable(g.foreground, bounds)?, 1.0),
            accent: lane(readable(g.accent, bounds)?, 1.0),
            optics: [sky.sun_altitude_deg, sky.sun_azimuth_deg, 0.32, 0.0],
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
