//! AG-XRUI v0.1 boundary. The caller selects the transport direction.
pub mod theme;
use scene_contract::{cockpit, FieldOfView, Layout, Pose, Slot};
use serde::{Deserialize, Serialize};
use std::error::Error;

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct Id(String);
impl TryFrom<String> for Id {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        if s.starts_with(|c: char| c.is_ascii_alphanumeric())
            && s.len() <= 96
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            Ok(Self(s))
        } else {
            Err("invalid registered identifier")
        }
    }
}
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
    pub surface_id: Id,
    pub app_id: Id,
    pub title: String,
    pub focus_epoch: u64,
    pub has_app_ctl: bool,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Pointer {
    Left,
    Right,
    Gaze,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Surface,
    Widget,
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
    pub aether_theme: Id,
    pub active_workspace: Id,
    pub focused_target: Option<Focus>,
    pub ray_targets: Vec<Target>,
    pub posture_state: Posture,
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
pub enum Material {
    #[serde(rename = "lumen.mist_card")]
    MistCard,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    CompactPill,
    SettingCard,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Widget {
    Label { text: String },
    Button { label: String, hit_deg: f64 },
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub surface_id: Id,
    pub material: Material,
    pub size_preset: Size,
    pub widgets: Vec<Widget>,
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
    #[serde(rename = "AG_XRUI_THEME_SYNTHESIZE")]
    ThemeSynthesize(theme::Theme),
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
    Card(Card),
    Theme {
        block: theme::AetherUniformBlock,
        name: String,
        persist_as: Option<Id>,
    },
    Ghost(Vec<Placement>),
    RequestPhysicalConfirmation(GateRequest),
    Undo,
}

pub fn compile(input: &[u8], source: Channel, fov: FieldOfView) -> Result<Command, Box<dyn Error>> {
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
        (_, Message::LayoutIntent(i)) => Command::Layout(i.solve(fov)?),
        (_, Message::PreviewGhost(i)) => Command::Ghost(i.solve(fov)?),
        (_, Message::SurfaceUpsert(c)) => {
            let mut buttons = 0;
            for w in &c.widgets {
                if let Widget::Button { hit_deg, .. } = w {
                    if *hit_deg < 2.2 {
                        return Err("button hit angle below 2.2 degrees".into());
                    }
                    buttons += 1;
                }
            }
            if c.widgets.is_empty() || buttons > 2 {
                return Err("card requires content and at most two buttons".into());
            }
            Command::Card(c)
        }
        (_, Message::ThemeSynthesize(t)) => {
            let block = t.compile()?;
            Command::Theme {
                block,
                name: t.name,
                persist_as: t.persist_as,
            }
        }
        (_, Message::TrustedGate(g)) => Command::RequestPhysicalConfirmation(g),
        (_, Message::Undo {}) => Command::Undo,
    })
}
