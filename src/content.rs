#![allow(dead_code)]
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct SiteContent {
    pub name: String,
    pub tagline: String,
    pub items: Vec<ItemData>,
    #[serde(default)]
    pub connections: Vec<ConnectionData>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectionData {
    pub from: String,
    pub to: String,
    pub label: String,
    pub control_offset_y: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemData {
    pub id: String,
    pub label: String,
    pub category: String,
    pub eyebrow: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub mesh: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub facts: Vec<FactData>,
    #[serde(default)]
    pub links: Vec<LinkData>,
    #[serde(default)]
    pub screenshots: Vec<ScreenshotData>,
    #[serde(default)]
    pub parts: Vec<PartData>,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub confirm_note: Option<String>,
    /// Callout tags shown around the object when it is open (top, upper right, lower right, bottom).
    #[serde(default)]
    pub callouts: Vec<CalloutData>,
    /// Architecture diagram drawn in the panel.
    #[serde(default)]
    pub architecture: Option<ArchData>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CalloutData {
    pub title: String,
    #[serde(default)]
    pub detail: String,
}

/// Diagram in a 320 x 200 grid: boxes centred on (x, y), arrows between them.
#[derive(Debug, Clone, Deserialize)]
pub struct ArchData {
    #[serde(default)]
    pub caption: String,
    pub nodes: Vec<ArchNode>,
    #[serde(default)]
    pub edges: Vec<ArchEdge>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArchNode {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub sub: String,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ArchEdge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PartData {
    pub id: String,
    pub label: String,
    pub eyebrow: String,
    pub title: String,
    #[serde(default)]
    pub shape: String,
    #[serde(default)]
    pub index: String,
    #[serde(default)]
    pub body: Vec<String>,
    #[serde(default)]
    pub confirm_notes: Vec<ConfirmNote>,
    #[serde(default)]
    pub facts: Vec<FactData>,
    #[serde(default)]
    pub links: Vec<LinkData>,
    #[serde(default)]
    pub screenshots: Vec<ScreenshotData>,
    #[serde(default)]
    pub parts: Vec<PartData>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmNote {
    pub text: String,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FactData {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub ember: bool,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LinkData {
    pub label: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScreenshotData {
    pub src: String,
    pub alt: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

pub fn load_content() -> SiteContent {
    const RAW: &str = include_str!("../content/content.json");
    serde_json::from_str(RAW).expect("valid content.json")
}
