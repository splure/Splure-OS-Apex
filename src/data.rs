use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    #[serde(rename = "type")]
    pub kind: String,
    pub path: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "kind")]
    pub value_kind: Option<String>,
    pub value: Option<Value>,
    pub start: Option<u32>,
    pub command: Option<String>,
    /// Playbooks only: "ti" runs the step as TrustedInstaller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runas: Option<String>,
    /// Playbooks only: skip the step unless this is clearly a desktop PC (or a VM).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub desktop_only: bool,
    /// Playbooks only: stop the install if this step fails.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub halt: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tweak {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(rename = "default", default)]
    pub on_by_default: bool,
    #[serde(default = "yes")]
    pub can_revert: bool,
    #[serde(default)]
    pub requires_restart: bool,
    #[serde(default)]
    pub restart_explorer: bool,
    #[serde(default)]
    pub detect: Vec<Step>,
    #[serde(default)]
    pub apply: Vec<Step>,
    #[serde(default)]
    pub revert: Vec<Step>,
}

#[derive(Deserialize, Clone)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub note: Option<String>,
    /// Quiet install options, for installers that refuse to run as administrator. Apex then
    /// starts the installer itself, because winget won't.
    #[serde(default, rename = "silentArgs")]
    pub silent_args: Option<String>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub brand_name: String,
    pub update_repo: String,
    pub website: String,
    pub github: String,
    pub donate: String,
    pub discord: String,
    pub christmas_start: String,
    pub christmas_end: String,
}

#[derive(Deserialize, Clone)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub ids: Vec<String>,
}

pub struct Catalog {
    pub tweaks: Vec<Tweak>,
    pub apps: Vec<AppEntry>,
    pub config: Config,
    pub presets: Vec<Preset>,
}

impl Catalog {
    pub fn load() -> Self {
        Self {
            tweaks: parse(include_str!("../data/tweaks.json")).unwrap_or_default(),
            apps: parse(include_str!("../data/apps.json")).unwrap_or_default(),
            config: parse(include_str!("../data/config.json")).unwrap_or_default(),
            presets: parse(include_str!("../data/presets.json")).unwrap_or_default(),
        }
    }
}

fn parse<T: DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}
