//! Geometry is in metres in surface-local space. +Y is up and gaze is -Z.

#[derive(Debug, PartialEq, Eq)]
pub enum FormFactor {
    StandaloneHmd,
    WirelessStreamHmd,
    TetheredArGlasses,
}
#[derive(Debug, PartialEq, Eq)]
pub enum TrackingDof {
    Three,
    Six,
}
#[derive(Debug, PartialEq, Eq)]
pub enum BlendMode {
    Opaque,
    AlphaBlend,
    Additive,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Controller,
    Hand,
    HeadRay,
    EyeGaze,
    HostKeyboardPointer,
    Touchpad,
}
pub struct DeviceCapabilityProfile {
    pub form_factor: FormFactor,
    pub tracking_dof: TrackingDof,
    pub horizontal: FieldOfView,
    pub vertical: FieldOfView,
    pub supported_blend_modes: Vec<BlendMode>,
    pub input_capabilities: Vec<Input>,
}

#[derive(Debug, Copy, Clone)]
pub struct FieldOfView(f64);
impl FieldOfView {
    pub fn degrees(angle: f64) -> Result<Self, &'static str> {
        if angle > 0.0 && angle < 180.0 {
            Ok(Self(angle))
        } else {
            Err("FOV must be between 0 and 180 degrees")
        }
    }
}

pub trait CompositorBackend {
    type Error;
    fn capabilities(&self) -> &DeviceCapabilityProfile;
    fn present(&mut self, scene: &Scene) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub yaw_deg: f64,
    pub width_deg: f64,
}
pub enum Layout {
    FocusOnly { focus: Slot },
    Arc([Slot; 3]),
    Orbit { focus: Slot, edge_hints: [Slot; 2] },
}
/// Slots describe visible extents. Orbit hints select neighbours without drawing a full side window.
pub fn cockpit(fov: FieldOfView) -> Result<Layout, &'static str> {
    const GAP: f64 = 3.0;
    const EDGE: f64 = 2.5;
    let span = fov.0;
    let slot = |yaw_deg, width_deg| Slot { yaw_deg, width_deg };
    if span < 44.0 {
        return Ok(Layout::FocusOnly {
            focus: slot(0.0, 0.8 * span),
        });
    }
    if span < 60.0 {
        let width = (0.8 * span).min(span - 2.0 * (EDGE + GAP));
        let edge = (span - EDGE) / 2.0;
        Ok(Layout::Orbit {
            focus: slot(0.0, width),
            edge_hints: [slot(-edge, EDGE), slot(edge, EDGE)],
        })
    } else {
        let step = ((span + GAP) / 3.0).min(35.0);
        Ok(Layout::Arc([
            slot(-step, step - GAP),
            slot(0.0, step - GAP),
            slot(step, step - GAP),
        ]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Quad,
    Cylinder(f64),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialSurfaceDesc {
    shape: Shape,
    width: f64,
    height: f64,
}
#[derive(Debug, PartialEq)]
pub struct Hit {
    pub t: f64,
    pub uv: [f64; 2],
}

impl SpatialSurfaceDesc {
    /// Width is arc length on a cylinder centred on the Y axis, with the midpoint at -R.
    pub fn new(width: f64, height: f64, radius: Option<f64>) -> Result<Self, &'static str> {
        if !(width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0) {
            return Err("surface dimensions must be finite and positive");
        }
        let shape = match radius {
            None => Shape::Quad,
            Some(r) if r.is_finite() && r > 0.0 && width / r < std::f64::consts::TAU => {
                Shape::Cylinder(r)
            }
            Some(_) => return Err("invalid cylinder radius or arc extent"),
        };
        Ok(Self {
            shape,
            width,
            height,
        })
    }

    pub fn point(&self, [u, v]: [f64; 2]) -> [f64; 3] {
        let x = (u - 0.5) * self.width;
        let y = (0.5 - v) * self.height;
        match self.shape {
            Shape::Quad => [x, y, 0.0],
            Shape::Cylinder(r) => [r * (x / r).sin(), y, -r * (x / r).cos()],
        }
    }

    pub fn intersect(&self, [x, y, z]: [f64; 3], [dx, dy, dz]: [f64; 3]) -> Option<Hit> {
        let hit = |t: f64| {
            if !(t > 0.0 && t.is_finite()) {
                return None;
            }
            let across = match self.shape {
                Shape::Quad => x + t * dx,
                Shape::Cylinder(r) => r * (x + t * dx).atan2(-(z + t * dz)),
            };
            let uv = [0.5 + across / self.width, 0.5 - (y + t * dy) / self.height];
            uv.iter()
                .all(|n| (0.0..=1.0).contains(n))
                .then_some(Hit { t, uv })
        };
        match self.shape {
            Shape::Quad => hit(-z / dz),
            Shape::Cylinder(r) => {
                let a = dx * dx + dz * dz;
                let b = x * dx + z * dz;
                let disc = b * b - a * (x * x + z * z - r * r);
                if a == 0.0 || disc < 0.0 {
                    return None;
                }
                let root = disc.sqrt();
                hit((-b - root) / a).or_else(|| hit((-b + root) / a))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    yaw_deg: f64,
    pitch_deg: f64,
    distance_m: f64,
}
impl Pose {
    pub fn new(yaw_deg: f64, pitch_deg: f64, distance_m: f64) -> Result<Self, &'static str> {
        if !(-35.0..=35.0).contains(&yaw_deg)
            || !(-25.0..=10.0).contains(&pitch_deg)
            || !distance_m.is_finite()
            || distance_m < 0.6
        {
            return Err("pose outside the angular comfort band or minimum distance");
        }
        Ok(Self {
            yaw_deg,
            pitch_deg,
            distance_m,
        })
    }
    pub fn spherical(self) -> [f64; 3] {
        [self.yaw_deg, self.pitch_deg, self.distance_m]
    }
    fn direction(self) -> [f64; 3] {
        let (s, c) = self.yaw_deg.to_radians().sin_cos();
        let (p, h) = self.pitch_deg.to_radians().sin_cos();
        [h * s, p, h * c]
    }
}
/// Rest-to-rest critically damped step, within 1% at 280 ms; yaw takes the short arc.
pub fn transition(from: Pose, to: Pose, elapsed: std::time::Duration) -> Pose {
    let t = elapsed.as_secs_f64() * 24.0;
    let progress = 1.0 - (1.0 + t) * (-t).exp();
    let a = from.direction();
    let b = to.direction();
    let angle = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
        .clamp(-1.0, 1.0)
        .acos();
    let (left, right) = if angle < 1e-8 {
        (1.0 - progress, progress)
    } else {
        (
            ((1.0 - progress) * angle).sin() / angle.sin(),
            (progress * angle).sin() / angle.sin(),
        )
    };
    let [x, y, z] = std::array::from_fn(|i| left * a[i] + right * b[i]);
    Pose {
        yaw_deg: x.atan2(z).to_degrees(),
        pitch_deg: y.atan2(x.hypot(z)).to_degrees().clamp(-25.0, 10.0),
        distance_m: from.distance_m + (to.distance_m - from.distance_m) * progress,
    }
}

#[derive(Debug, PartialEq)]
pub struct Window {
    pub id: String,
    pub surface: SpatialSurfaceDesc,
    pub pose: Pose,
}
#[derive(Debug, PartialEq)]
pub struct Scene {
    pub windows: Vec<Window>,
    pub theme: String,
}

pub struct SpatialUndoStack {
    current: Scene,
    previous: Vec<Scene>,
}
impl SpatialUndoStack {
    pub fn new(initial: Scene) -> Self {
        Self {
            current: initial,
            previous: Vec::new(),
        }
    }
    pub fn current(&self) -> &Scene {
        &self.current
    }
    pub fn apply(&mut self, next: Scene) {
        self.previous
            .push(std::mem::replace(&mut self.current, next));
    }
    pub fn undo(&mut self) -> Result<(), &'static str> {
        self.current = self
            .previous
            .pop()
            .ok_or("no spatial transaction to undo")?;
        Ok(())
    }
}
