//! Playbook installer logic: manifest, options, requirement checks and stage runner.
//! Generic over the step type so the app can reuse its own step engine.
//!
//! A playbook is a folder with `playbook.json` (and usually an `Executables`
//! folder of scripts). It has option pages the user picks from, and stages. A
//! stage with an `option` only runs when that option is selected.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound(deserialize = "S: DeserializeOwned", serialize = "S: Serialize"))]
pub struct Manifest<S> {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Supported Windows build numbers, e.g. 22631. Empty means any.
    #[serde(default)]
    pub supported_builds: Vec<u32>,
    #[serde(default)]
    pub requirements: Vec<Requirement>,
    #[serde(default)]
    pub options: Vec<OptionPage>,
    pub stages: Vec<Stage<S>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Requirement {
    Administrator,
    DefenderRealtimeOff,
    NoThirdPartyAntivirus,
    NoPendingReboot,
    PluggedIn,
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionKind {
    Checkbox,
    Radio,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionPage {
    pub kind: OptionKind,
    pub title: String,
    pub items: Vec<OptionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound(deserialize = "S: DeserializeOwned", serialize = "S: Serialize"))]
pub struct Stage<S> {
    pub name: String,
    /// Only runs when this option id is selected. None means always.
    #[serde(default)]
    pub option: Option<String>,
    pub steps: Vec<S>,
}

#[derive(Debug, Default, Clone)]
pub struct HostFacts {
    pub build: u32,
    pub is_admin: bool,
    pub defender_realtime_on: bool,
    /// Names of other antivirus programs, empty when there are none.
    pub third_party_av: String,
    pub pending_reboot: bool,
    pub on_battery: bool,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub ok: bool,
    pub message: String,
}

pub fn parse<S: DeserializeOwned>(json: &str) -> Result<Manifest<S>, String> {
    serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

pub fn check<S>(m: &Manifest<S>, host: &HostFacts) -> Vec<Check> {
    let mut out = Vec::new();
    if !m.supported_builds.is_empty() {
        out.push(Check {
            ok: m.supported_builds.contains(&host.build),
            message: if host.build == 0 {
                "Windows version could not be read".to_string()
            } else {
                format!("Windows build {} is supported", host.build)
            },
        });
    }
    let antivirus = format!("Uninstall {} (antivirus), restart, then press Re-check", host.third_party_av);
    for r in &m.requirements {
        let (ok, msg) = match r {
            Requirement::Administrator => (host.is_admin, "Running as administrator"),
            Requirement::DefenderRealtimeOff => (!host.defender_realtime_on, "Defender real-time protection is off"),
            Requirement::NoThirdPartyAntivirus if !host.third_party_av.is_empty() => (false, antivirus.as_str()),
            Requirement::NoThirdPartyAntivirus => (true, "No third-party antivirus installed"),
            Requirement::NoPendingReboot => (!host.pending_reboot, "No restart pending"),
            Requirement::PluggedIn => (!host.on_battery, "Plugged in (not on battery)"),
            Requirement::Offline => (!host.online, "Network is disconnected"),
        };
        out.push(Check { ok, message: msg.into() });
    }
    out
}

pub fn all_ok(checks: &[Check]) -> bool {
    checks.iter().all(|c| c.ok)
}

/// The options a fresh install starts with.
pub fn default_selection<S>(m: &Manifest<S>) -> HashSet<String> {
    m.options.iter().flat_map(|p| p.items.iter()).filter(|i| i.default).map(|i| i.id.clone()).collect()
}

/// Flips a checkbox, or selects a radio item and deselects its siblings.
pub fn toggle<S>(m: &Manifest<S>, selected: &mut HashSet<String>, id: &str) {
    for page in &m.options {
        if page.items.iter().any(|i| i.id == id) {
            match page.kind {
                OptionKind::Checkbox => {
                    if !selected.remove(id) {
                        selected.insert(id.to_string());
                    }
                }
                OptionKind::Radio => {
                    for i in &page.items {
                        selected.remove(&i.id);
                    }
                    selected.insert(id.to_string());
                }
            }
        }
    }
}

fn active<'a, S>(m: &'a Manifest<S>, selected: &'a HashSet<String>) -> impl Iterator<Item = &'a Stage<S>> {
    m.stages.iter().filter(move |s| s.option.as_ref().map_or(true, |o| selected.contains(o)))
}

pub fn step_count<S>(m: &Manifest<S>, selected: &HashSet<String>) -> usize {
    active(m, selected).map(|s| s.steps.len()).sum()
}

/// Runs the selected stages in order. `stage` gets each stage's steps and may
/// batch them; the first error stops the run.
pub fn run<S>(
    m: &Manifest<S>,
    selected: &HashSet<String>,
    mut stage: impl FnMut(&[S]) -> Result<(), String>,
    mut progress: impl FnMut(&str),
) -> Result<(), String> {
    for s in active(m, selected) {
        progress(&s.name);
        stage(&s.steps).map_err(|e| format!("{}: {e}", s.name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = r#"{"name":"Splure OS","version":"1.0","supported_builds":[22631],
      "requirements":["Administrator","DefenderRealtimeOff","PluggedIn"],
      "options":[
        {"kind":"checkbox","title":"T","items":[{"id":"a","text":"A","default":true},{"id":"b","text":"B"}]},
        {"kind":"radio","title":"R","items":[{"id":"x","text":"X","default":true},{"id":"y","text":"Y"}]}],
      "stages":[{"name":"Always","steps":["s1"]},{"name":"A","option":"a","steps":["a1","a2"]},
                {"name":"B","option":"b","steps":["b1"]},{"name":"Y","option":"y","steps":["y1"]}]}"#;

    #[test]
    fn checks() {
        let m: Manifest<String> = parse(M).unwrap();
        let host = HostFacts { build: 22631, is_admin: true, defender_realtime_on: true, ..Default::default() };
        let c = check(&m, &host);
        assert_eq!(c.len(), 4);
        assert!(c[0].ok && c[1].ok && !c[2].ok && c[3].ok && !all_ok(&c));
    }

    #[test]
    fn names_the_antivirus_to_remove() {
        let m: Manifest<String> = parse(r#"{"name":"","version":"","requirements":["NoThirdPartyAntivirus"],"stages":[]}"#).unwrap();
        assert!(all_ok(&check(&m, &HostFacts::default())));
        let c = check(&m, &HostFacts { third_party_av: "McAfee".into(), ..Default::default() });
        assert!(!c[0].ok && c[0].message.contains("McAfee"));
    }

    #[test]
    fn options_gate_stages() {
        let m: Manifest<String> = parse(M).unwrap();
        let mut sel = default_selection(&m);
        assert_eq!(step_count(&m, &sel), 3);
        toggle(&m, &mut sel, "b");
        toggle(&m, &mut sel, "a");
        toggle(&m, &mut sel, "y");
        assert!(!sel.contains("x") && sel.contains("y") && sel.contains("b") && !sel.contains("a"));
        let mut seen = vec![];
        run(&m, &sel, |steps| { seen.extend(steps.iter().cloned()); Ok(()) }, |_| {}).unwrap();
        assert_eq!(seen, ["s1", "b1", "y1"]);
    }

    #[test]
    fn stops_on_failure() {
        let m: Manifest<String> = parse(M).unwrap();
        let sel = default_selection(&m);
        let mut n = 0;
        let err = run(&m, &sel, |_| { n += 1; if n == 2 { Err("boom".into()) } else { Ok(()) } }, |_| {}).unwrap_err();
        assert_eq!(err, "A: boom");
    }
}
