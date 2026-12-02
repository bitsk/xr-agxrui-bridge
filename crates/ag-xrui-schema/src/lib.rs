//! AG-XRUI v0.1 boundary. The caller selects the transport direction.
pub mod theme;
use scene_contract::{cockpit, FieldOfView, Layout, Pose, Slot};
use serde::{Deserialize, Serialize};
use std::error::Error;
use xr_component_ipc::{AetherPreset, SemanticScene, SemanticWindow};
pub use xr_component_ipc::{
    CognitiveWidgetSurface as Card, WidgetDelta as DataModelDelta, WidgetId as Id,
};
pub use xr_component_ipc::{SemanticPointer as Pointer, SemanticTargetKind as TargetKind};

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Posture {
    Seated,
    Standing,
    Walking,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Focus {
    #[serde(default)]
    pub fullscreen: bool,
    pub surface_id: Id,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub focus_epoch: u64,
    pub has_app_ctl: Option<bool>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub pointer_id: Pointer,
    pub target_kind: TargetKind,
    pub id: Id,
    pub local_px: [u32; 2],
    pub distance_m: f64,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Deixis {
    pub aether_theme: Option<Id>,
    pub active_workspace: Id,
    pub focused_target: Option<Focus>,
    #[serde(default)]
    pub windows: Vec<SemanticWindow>,
    pub ray_targets: Vec<Target>,
    pub posture_state: Option<Posture>,
    pub horizontal_fov_deg: Option<f64>,
}

impl TryFrom<SemanticScene> for Deixis {
    type Error = &'static str;

    fn try_from(scene: SemanticScene) -> Result<Self, Self::Error> {
        Ok(Self {
            aether_theme: scene.aether_theme.map(Id::try_from).transpose()?,
            active_workspace: scene.active_workspace.to_string().try_into()?,
            focused_target: scene
                .focused_target
                .map(|focused| -> Result<_, Self::Error> {
                    Ok(Focus {
                        fullscreen: focused.fullscreen,
                        surface_id: focused.surface_id.try_into()?,
                        app_id: focused.app_id,
                        title: focused.title,
                        focus_epoch: focused.focus_epoch,
                        has_app_ctl: None,
                    })
                })
                .transpose()?,
            windows: scene.windows,
            ray_targets: scene
                .ray_targets
                .into_iter()
                .map(|hit| -> Result<_, Self::Error> {
                    Ok(Target {
                        pointer_id: hit.pointer_id,
                        target_kind: hit.target_kind,
                        id: hit.id.try_into()?,
                        local_px: hit.local_px,
                        distance_m: f64::from(hit.distance_m),
                    })
                })
                .collect::<Result<_, _>>()?,
            posture_state: None,
            horizontal_fov_deg: scene.horizontal_fov_deg.map(f64::from),
        })
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Template {
    CockpitArc,
    FocusReading,
    PassthroughHud,
    SideBySideCompare,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    template: Template,
    targets: Vec<Id>,
    pitch_deg: f64,
    distance_m: f64,
    aether_preset: Option<AetherPreset>,
}
#[derive(Debug, Serialize)]
pub struct Placement {
    pub target: Id,
    #[serde(serialize_with = "spherical_pose")]
    pub pose: Pose,
    pub width_deg: f64,
    pub start_ms: u32,
    pub visible: bool,
}
fn spherical_pose<S: serde::Serializer>(pose: &Pose, writer: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    let [yaw, pitch, distance] = pose.spherical();
    let mut fields = writer.serialize_struct("Pose", 3)?;
    fields.serialize_field("yaw_deg", &yaw)?;
    fields.serialize_field("pitch_deg", &pitch)?;
    fields.serialize_field("distance_m", &distance)?;
    fields.end()
}

impl Intent {
    fn solve(self, fov: FieldOfView) -> Result<Vec<Placement>, &'static str> {
        let cockpit = cockpit(fov)?;
        let wide = matches!(cockpit, Layout::Arc(_));
        let focus_only = matches!(cockpit, Layout::FocusOnly { .. });
        let (left, center, right) = match cockpit {
            Layout::FocusOnly { focus } => (focus, focus, focus),
            Layout::Arc([l, c, r]) => (l, c, r),
            Layout::Orbit {
                focus,
                edge_hints: [l, r],
            } => (l, focus, r),
        };
        let slots = match self.template {
            Template::CockpitArc => vec![center, left, right],
            Template::FocusReading => vec![center],
            Template::PassthroughHud => vec![right],
            Template::SideBySideCompare if wide => {
                let yaw = (center.width_deg + 3.0) / 2.0;
                [-yaw, yaw]
                    .map(|yaw_deg| Slot {
                        yaw_deg,
                        width_deg: center.width_deg,
                    })
                    .into()
            }
            Template::SideBySideCompare => vec![center, right],
        };
        if self.targets.len() != slots.len() {
            return Err("target count does not match layout template");
        }
        for (i, id) in self.targets.iter().enumerate() {
            if self.targets[..i].contains(id) {
                return Err("duplicate layout target");
            }
        }
        self.targets
            .into_iter()
            .zip(slots)
            .enumerate()
            .map(|(i, (target, s))| {
                Ok(Placement {
                    target,
                    pose: Pose::new(s.yaw_deg, self.pitch_deg, self.distance_m)?,
                    width_deg: s.width_deg,
                    start_ms: i as u32 * 40,
                    visible: !focus_only || i == 0,
                })
            })
            .collect()
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SensitiveAction {
    Snapshot,
    ReadClipboard,
    ChangeNetwork,
    SystemRecovery,
    PairDevice,
    SendFile,
    Microphone,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GateRequest {
    pub action: SensitiveAction,
    pub target: Id,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompanionIntent {
    Docked,
    Working { progress_percent: u8 },
    Deictic { target: Id },
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "SCREAMING_SNAKE_CASE",
    deny_unknown_fields
)]
enum Message {
    #[serde(rename = "AG_XRUI_DEIXIS_FRAME")]
    DeixisFrame(Deixis),
    #[serde(rename = "AG_XRUI_LAYOUT_INTENT")]
    LayoutIntent(Intent),
    #[serde(rename = "AG_XRUI_SURFACE_UPSERT")]
    SurfaceUpsert(Card),
    #[serde(rename = "AG_XRUI_DATA_MODEL_DELTA")]
    DataModelDelta(DataModelDelta),
    #[serde(rename = "AG_XRUI_THEME_SYNTHESIZE")]
    ThemeSynthesize(theme::Theme),
    #[serde(rename = "AG_XRUI_COMPANION_PRESENCE")]
    CompanionPresence(CompanionIntent),
    #[serde(rename = "AG_XRUI_PREVIEW_GHOST")]
    PreviewGhost(Intent),
    #[serde(rename = "AG_XRUI_TRUSTED_GATE")]
    TrustedGate(GateRequest),
    #[serde(rename = "AG_XRUI_UNDO")]
    Undo {},
}
#[derive(Clone, Copy)]
pub enum Channel {
    Agent,
    SceneTap,
}
#[derive(Debug, Serialize)]
#[serde(tag = "operation", content = "parameters", rename_all = "snake_case")]
pub enum Command {
    Deixis(Deixis),
    Layout(Vec<Placement>),
    LayoutWithAether {
        placements: Vec<Placement>,
        preset: AetherPreset,
    },
    Card(Card),
    DataModelDelta(DataModelDelta),
    Theme {
        block: theme::AetherUniformBlock,
        name: String,
        persist_as: Option<Id>,
    },
    Ghost(Vec<Placement>),
    Companion(CompanionIntent),
    RequestPhysicalConfirmation(GateRequest),
    Undo,
}

pub fn compile(input: &[u8], source: Channel, fov: FieldOfView) -> Result<Command, Box<dyn Error>> {
    compile_for_view(input, source, || Ok(fov))
}

pub fn compile_for_view(
    input: &[u8],
    source: Channel,
    view: impl FnOnce() -> Result<FieldOfView, Box<dyn Error>>,
) -> Result<Command, Box<dyn Error>> {
    let msg = serde_json::from_slice(input)?;
    Ok(match (source, msg) {
        (Channel::SceneTap, Message::DeixisFrame(d)) => {
            if d.ray_targets.iter().any(|t| t.distance_m < 0.0) {
                return Err("negative ray hit distance".into());
            }
            for (i, hit) in d.ray_targets.iter().enumerate() {
                if d.ray_targets[..i]
                    .iter()
                    .any(|other| other.pointer_id == hit.pointer_id)
                {
                    return Err("duplicate ray target for pointer".into());
                }
            }
            Command::Deixis(d)
        }
        (Channel::SceneTap, _) | (_, Message::DeixisFrame(_)) => {
            return Err("event on wrong transport direction".into())
        }
        (_, Message::LayoutIntent(i)) => {
            let preset = i.aether_preset;
            let placements = i.solve(view()?)?;
            match preset {
                Some(preset) => Command::LayoutWithAether { placements, preset },
                None => Command::Layout(placements),
            }
        }
        (_, Message::PreviewGhost(i)) => {
            if i.aether_preset.is_some() {
                return Err("a ghost preview cannot change the Aether preset".into());
            }
            Command::Ghost(i.solve(view()?)?)
        }
        (_, Message::SurfaceUpsert(c)) => {
            c.validate()?;
            Command::Card(c)
        }
        (_, Message::DataModelDelta(delta)) => {
            delta.validate()?;
            Command::DataModelDelta(delta)
        }
        (_, Message::ThemeSynthesize(t)) => {
            let block = t.compile()?;
            Command::Theme {
                block,
                name: t.name,
                persist_as: t.persist_as,
            }
        }
        (_, Message::CompanionPresence(CompanionIntent::Working { progress_percent }))
            if progress_percent > 100 =>
        {
            return Err("companion progress exceeds 100 percent".into());
        }
        (_, Message::CompanionPresence(presence)) => Command::Companion(presence),
        (_, Message::TrustedGate(g)) => Command::RequestPhysicalConfirmation(g),
        (_, Message::Undo {}) => Command::Undo,
    })
}
