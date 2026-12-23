//! Checks the bundled catalog in `data/*.json`.
//!
//! `build.rs` runs this and fails the build on any problem, because at run
//! time `Catalog::load` turns a bad file into an empty list without a word.
//! It parses with the same structs as the app (`crate::data`), so what passes
//! here is what the app will load.

use crate::data::{AppEntry, Config, Preset, Step, Tweak};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashSet;

/// Categories that have a page in the UI (`Page::category` in `src/ui.rs`).
/// A tweak in any other category never shows up.
pub const CATEGORIES: [&str; 3] = ["Tweaks", "Debloat", "Customization"];

/// Step types `engine::tweaks::matches` understands. Anything else reads as "off".
const DETECT_TYPES: [&str; 8] = [
    "registry",
    "registrymissing",
    "registrykeyexists",
    "registrykeymissing",
    "service",
    "fileexists",
    "filemissing",
    "powershell",
];

/// Step types `engine::tweaks::run_steps` understands. Anything else errors at apply time.
const ACTION_TYPES: [&str; 6] = [
    "registry",
    "registrydelete",
    "registrydeletekey",
    "service",
    "cmd",
    "powershell",
];

/// Value kinds `engine::registry::set` understands.
const REG_KINDS: [&str; 4] = ["dword", "qword", "string", "expandstring"];

const HIVES: [&str; 8] = [
    "HKLM",
    "HKEY_LOCAL_MACHINE",
    "HKCU",
    "HKEY_CURRENT_USER",
    "HKCR",
    "HKEY_CLASSES_ROOT",
    "HKU",
    "HKEY_USERS",
];

pub struct Files<'a> {
    pub tweaks: &'a str,
    pub apps: &'a str,
    pub config: &'a str,
    pub presets: &'a str,
}

/// Returns every problem found, each prefixed with the file it is in.
/// Empty means the catalog is good.
pub fn check(f: &Files) -> Vec<String> {
    let mut errs = Vec::new();

    let tweaks: Option<Vec<Tweak>> = parse("tweaks.json", f.tweaks, &mut errs);
    let apps: Option<Vec<AppEntry>> = parse("apps.json", f.apps, &mut errs);
    let _: Option<Config> = parse("config.json", f.config, &mut errs);
    let presets: Option<Vec<Preset>> = parse("presets.json", f.presets, &mut errs);

    if let Some(tweaks) = &tweaks {
        check_tweaks(tweaks, &mut errs);
    }
    if let Some(apps) = &apps {
        check_apps(apps, &mut errs);
    }
    if let (Some(presets), Some(tweaks)) = (&presets, &tweaks) {
        check_presets(presets, tweaks, &mut errs);
    }
    errs
}

fn parse<T: DeserializeOwned>(file: &str, s: &str, errs: &mut Vec<String>) -> Option<T> {
    match serde_json::from_str(s.trim_start_matches('\u{feff}')) {
        Ok(v) => Some(v),
        Err(e) => {
            errs.push(format!("{file}: {e}"));
            None
        }
    }
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn check_tweaks(tweaks: &[Tweak], errs: &mut Vec<String>) {
    if tweaks.is_empty() {
        errs.push("tweaks.json: no tweaks".into());
    }
    let mut seen = HashSet::new();
    for (i, t) in tweaks.iter().enumerate() {
        let at = if blank(&t.id) {
            format!("tweaks.json: tweak #{}", i + 1)
        } else {
            format!("tweaks.json: '{}'", t.id)
        };
        if blank(&t.id) {
            errs.push(format!("{at}: empty 'id'"));
        } else if !seen.insert(t.id.as_str()) {
            errs.push(format!("{at}: duplicate id"));
        }
        if blank(&t.name) {
            errs.push(format!("{at}: empty 'name'"));
        }
        if !CATEGORIES.iter().any(|c| c.eq_ignore_ascii_case(&t.category)) {
            errs.push(format!(
                "{at}: category '{}' has no page (use one of {})",
                t.category,
                CATEGORIES.join(", ")
            ));
        }
        if t.apply.is_empty() {
            errs.push(format!("{at}: 'apply' is empty"));
        }
        if t.can_revert && t.revert.is_empty() {
            errs.push(format!(
                "{at}: 'revert' is empty but canRevert is true (set \"canRevert\": false if it is one-way)"
            ));
        }
        for (n, s) in t.detect.iter().enumerate() {
            check_step(&format!("{at}: detect[{n}]"), s, &DETECT_TYPES, true, errs);
        }
        for (n, s) in t.apply.iter().enumerate() {
            check_step(&format!("{at}: apply[{n}]"), s, &ACTION_TYPES, false, errs);
        }
        for (n, s) in t.revert.iter().enumerate() {
            check_step(&format!("{at}: revert[{n}]"), s, &ACTION_TYPES, false, errs);
        }
    }
}

fn check_step(at: &str, s: &Step, allowed: &[&str], detect: bool, errs: &mut Vec<String>) {
    let kind = s.kind.to_ascii_lowercase();
    if !allowed.contains(&kind.as_str()) {
        errs.push(format!(
            "{at}: unknown step type '{}' (expected one of {})",
            s.kind,
            allowed.join(", ")
        ));
        return;
    }
    let has = |v: &Option<String>| v.as_deref().is_some_and(|x| !blank(x));
    let mut need = |ok: bool, field: &str| {
        if !ok {
            errs.push(format!("{at}: '{}' step needs '{field}'", s.kind));
        }
    };
    match kind.as_str() {
        "registry" => {
            need(has(&s.path), "path");
            need(s.value.is_some(), "value");
        }
        "registrymissing" | "registrykeyexists" | "registrykeymissing" | "registrydelete"
        | "registrydeletekey" | "fileexists" | "filemissing" => need(has(&s.path), "path"),
        "service" => {
            need(has(&s.name), "name");
            need(s.start.is_some(), "start");
        }
        "cmd" | "powershell" => need(has(&s.command), "command"),
        _ => {}
    }
    if kind.starts_with("registry") {
        if let Some(p) = s.path.as_deref().filter(|p| !blank(p)) {
            let hive = p.split('\\').next().unwrap_or("");
            if !HIVES.iter().any(|h| h.eq_ignore_ascii_case(hive)) {
                errs.push(format!("{at}: unknown registry hive in '{p}'"));
            }
        }
    }
    if kind == "registry" {
        let vk = s.value_kind.as_deref().unwrap_or("DWord").to_ascii_lowercase();
        // Detect steps compare against whatever type is there; only writes use 'kind'.
        if !detect && !REG_KINDS.contains(&vk.as_str()) {
            errs.push(format!(
                "{at}: unsupported registry kind '{}' (expected DWord, QWord, String or ExpandString)",
                s.value_kind.as_deref().unwrap_or("")
            ));
        } else if !detect && (vk == "dword" || vk == "qword") {
            if let Some(v) = &s.value {
                if !is_number(v) {
                    errs.push(format!("{at}: {vk} value {v} is not a number"));
                }
            }
        }
    }
}

/// Mirrors what `engine::registry::parse_num` accepts.
fn is_number(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.as_u64().is_some() || n.as_i64().is_some(),
        Value::String(s) => {
            let s = s.trim();
            match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                Some(hex) => u64::from_str_radix(hex, 16).is_ok(),
                None => s.parse::<u64>().is_ok() || s.parse::<i64>().is_ok(),
            }
        }
        _ => false,
    }
}

fn check_apps(apps: &[AppEntry], errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for (i, a) in apps.iter().enumerate() {
        if blank(&a.id) {
            errs.push(format!("apps.json: app #{}: empty 'id'", i + 1));
        } else if !seen.insert(a.id.to_ascii_lowercase()) {
            errs.push(format!("apps.json: '{}': duplicate id", a.id));
        }
        if blank(&a.name) {
            errs.push(format!("apps.json: app #{}: empty 'name'", i + 1));
        }
    }
}

fn check_presets(presets: &[Preset], tweaks: &[Tweak], errs: &mut Vec<String>) {
    let ids: HashSet<&str> = tweaks.iter().map(|t| t.id.as_str()).collect();
    for (i, p) in presets.iter().enumerate() {
        let at = if blank(&p.name) {
            errs.push(format!("presets.json: preset #{}: empty 'name'", i + 1));
            format!("presets.json: preset #{}", i + 1)
        } else {
            format!("presets.json: '{}'", p.name)
        };
        if p.ids.is_empty() {
            errs.push(format!("{at}: no tweak ids"));
        }
        for id in &p.ids {
            if !ids.contains(id.as_str()) {
                errs.push(format!("{at}: no tweak with id '{id}'"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWEAK: &str = r#"[{
        "id": "a", "name": "A", "category": "Tweaks",
        "detect": [{ "type": "registry", "path": "HKLM\\X", "name": "V", "value": 1 }],
        "apply":  [{ "type": "registry", "path": "HKLM\\X", "name": "V", "kind": "DWord", "value": 1 }],
        "revert": [{ "type": "registryDelete", "path": "HKLM\\X", "name": "V" }]
    }]"#;

    fn run(tweaks: &str, presets: &str) -> Vec<String> {
        check(&Files {
            tweaks,
            apps: r#"[{ "id": "Git.Git", "name": "Git" }]"#,
            config: "{}",
            presets,
        })
    }

    fn has(errs: &[String], needle: &str) -> bool {
        errs.iter().any(|e| e.contains(needle))
    }

    #[test]
    fn bundled_catalog_is_valid() {
        let errs = check(&Files {
            tweaks: include_str!("../data/tweaks.json"),
            apps: include_str!("../data/apps.json"),
            config: include_str!("../data/config.json"),
            presets: include_str!("../data/presets.json"),
        });
        assert!(errs.is_empty(), "{}", errs.join("\n"));
    }

    #[test]
    fn minimal_catalog_passes() {
        assert_eq!(run(TWEAK, r#"[{ "name": "P", "ids": ["a"] }]"#), Vec::<String>::new());
    }

    #[test]
    fn bad_json_fails() {
        let errs = run(&TWEAK.replace("}]", "},]"), "[]");
        assert!(has(&errs, "tweaks.json: trailing comma"), "{errs:?}");
    }

    #[test]
    fn wrong_shape_fails() {
        let errs = run(r#"[{ "id": "a" }]"#, "[]");
        assert!(has(&errs, "missing field `name`"), "{errs:?}");
    }

    #[test]
    fn unknown_step_type_fails() {
        let errs = run(&TWEAK.replace("registryDelete", "regDelete"), "[]");
        assert!(has(&errs, "revert[0]: unknown step type 'regDelete'"), "{errs:?}");
    }

    #[test]
    fn action_type_in_detect_fails() {
        let errs = run(&TWEAK.replacen(r#""type": "registry""#, r#""type": "cmd""#, 1), "[]");
        assert!(has(&errs, "detect[0]: unknown step type 'cmd'"), "{errs:?}");
    }

    #[test]
    fn missing_preset_id_fails() {
        let errs = run(TWEAK, r#"[{ "name": "P", "ids": ["a", "nope"] }]"#);
        assert!(has(&errs, "'P': no tweak with id 'nope'"), "{errs:?}");
    }

    #[test]
    fn duplicate_id_fails() {
        let two = format!("[{0},{0}]", &TWEAK[1..TWEAK.len() - 1]);
        assert!(has(&run(&two, "[]"), "'a': duplicate id"));
    }

    #[test]
    fn missing_field_and_bad_kind_fail() {
        let t = TWEAK
            .replace(r#""kind": "DWord""#, r#""kind": "Binary""#)
            .replace(r#""type": "registryDelete", "path": "HKLM\\X","#, r#""type": "registryDelete","#);
        let errs = run(&t, "[]");
        assert!(has(&errs, "unsupported registry kind 'Binary'"), "{errs:?}");
        assert!(has(&errs, "revert[0]: 'registryDelete' step needs 'path'"), "{errs:?}");
    }

    #[test]
    fn unknown_category_and_hive_fail() {
        let t = TWEAK.replace("\"Tweaks\"", "\"Tweak\"").replacen("HKLM", "HKXX", 1);
        let errs = run(&t, "[]");
        assert!(has(&errs, "category 'Tweak' has no page"), "{errs:?}");
        assert!(has(&errs, "unknown registry hive"), "{errs:?}");
    }
}
