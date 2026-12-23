use std::path::PathBuf;

use super::registry::{self, Raw};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const FOLDER: &str = r"Microsoft\Windows\Start Menu\Programs\Startup";

#[derive(Clone)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub scope: &'static str,
    pub enabled: bool,
    key: String,
    approved: String,
}

fn enabled(approved: &str, key: &str) -> bool {
    registry::get_raw(approved, key)
        .and_then(|r| r.bytes().first().copied())
        .map_or(true, |b| b & 1 == 0)
}

fn item(
    name: String,
    command: String,
    scope: &'static str,
    key: String,
    approved: String,
) -> StartupItem {
    StartupItem {
        enabled: enabled(&approved, &key),
        name,
        command,
        scope,
        key,
        approved,
    }
}

pub fn list() -> Vec<StartupItem> {
    let mut out = vec![];
    let runs = [
        (
            format!(r"HKCU\{RUN}"),
            format!(r"HKCU\{APPROVED}\Run"),
            "Current user",
        ),
        (
            format!(r"HKLM\{RUN}"),
            format!(r"HKLM\{APPROVED}\Run"),
            "All users",
        ),
        (
            r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".to_string(),
            format!(r"HKLM\{APPROVED}\Run32"),
            "All users",
        ),
    ];
    for (run, approved, scope) in runs {
        for (name, command) in registry::strings(&run) {
            if name.is_empty() {
                continue;
            }
            out.push(item(name.clone(), command, scope, name, approved.clone()));
        }
    }

    let folders = [
        (
            "APPDATA",
            format!(r"HKCU\{APPROVED}\StartupFolder"),
            "Current user",
        ),
        (
            "ProgramData",
            format!(r"HKLM\{APPROVED}\StartupFolder"),
            "All users",
        ),
    ];
    for (env, approved, scope) in folders {
        let Ok(root) = std::env::var(env) else {
            continue;
        };
        let dir = PathBuf::from(root).join(FOLDER);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let file = e.file_name().to_string_lossy().to_string();
            if !path.is_file() || file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file.clone());
            out.push(item(
                name,
                path.display().to_string(),
                scope,
                file,
                approved.clone(),
            ));
        }
    }

    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn set(item: &mut StartupItem, on: bool) -> Result<(), String> {
    let mut bytes = vec![if on { 2 } else { 3 }, 0, 0, 0];
    bytes.extend_from_slice(&[0; 8]);
    registry::set_raw(&item.approved, &item.key, &Raw::binary(bytes))?;
    item.enabled = enabled(&item.approved, &item.key);
    if item.enabled == on {
        Ok(())
    } else {
        Err("Windows didn't accept the change.".into())
    }
}
