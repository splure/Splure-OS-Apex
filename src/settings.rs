use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Settings {
    pub christmas_off: bool,
    pub page: usize,
    pub window: Option<WindowState>,
}

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(
        std::path::Path::new(&base)
            .join("SplureOSApex")
            .join("settings.json"),
    )
}

impl Settings {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn month_day(s: &str) -> Option<u16> {
    let (m, d) = s.trim().split_once('-')?;
    Some(m.parse::<u16>().ok()? * 100 + d.parse::<u16>().ok()?)
}

pub fn christmas_season(start: &str, end: &str) -> bool {
    let (m, d) = crate::win::local_month_day();
    let today = m * 100 + d;
    let start = month_day(start).unwrap_or(1201);
    let end = month_day(end).unwrap_or(1231);
    if start <= end {
        (start..=end).contains(&today)
    } else {
        today >= start || today <= end
    }
}
