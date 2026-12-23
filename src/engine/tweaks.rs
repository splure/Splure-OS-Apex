use super::process::{self, last_line};
use super::registry;
use crate::data::{Step, Tweak};

fn need<'a>(v: &'a Option<String>, field: &str) -> Result<&'a str, String> {
    v.as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing '{field}'"))
}

fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) => {
                let name = &after[..b];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[b + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn service_key(name: &str) -> String {
    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}")
}

fn matches(r: &Step) -> Result<bool, String> {
    Ok(match r.kind.to_ascii_lowercase().as_str() {
        "registry" => {
            let expected = r.value.as_ref().ok_or("Missing 'value'")?;
            registry::matches(
                registry::get(need(&r.path, "path")?, r.name.as_deref().unwrap_or("")),
                expected,
            )
        }
        "registrymissing" => {
            registry::get(need(&r.path, "path")?, r.name.as_deref().unwrap_or("")).is_none()
        }
        "registrykeyexists" => registry::key_exists(need(&r.path, "path")?),
        "registrykeymissing" => !registry::key_exists(need(&r.path, "path")?),
        "service" => {
            let path = service_key(need(&r.name, "name")?);
            if !registry::key_exists(&path) {
                true
            } else {
                matches!(registry::get(&path, "Start"), Some(registry::RegData::Dword(s)) if Some(s) == r.start)
            }
        }
        "fileexists" => std::path::Path::new(&expand_env(need(&r.path, "path")?)).exists(),
        "filemissing" => !std::path::Path::new(&expand_env(need(&r.path, "path")?)).exists(),
        "powershell" => {
            let res = process::powershell(need(&r.command, "command")?)?;
            last_line(&res.output).eq_ignore_ascii_case("true")
        }
        _ => false,
    })
}

pub fn detect(t: &Tweak) -> bool {
    !t.detect.is_empty() && t.detect.iter().all(|r| matches(r).unwrap_or(false))
}

pub fn run_steps(steps: &[Step], log: &mut dyn FnMut(String)) -> Result<(), String> {
    for a in steps {
        match a.kind.to_ascii_lowercase().as_str() {
            "registry" => registry::set(
                need(&a.path, "path")?,
                a.name.as_deref().unwrap_or(""),
                a.value_kind.as_deref().unwrap_or("DWord"),
                a.value.as_ref().ok_or("Missing 'value'")?,
            )?,
            "registrydelete" => {
                registry::delete_value(need(&a.path, "path")?, a.name.as_deref().unwrap_or(""))?
            }
            "registrydeletekey" => registry::delete_key(need(&a.path, "path")?)?,
            "service" => {
                let path = service_key(need(&a.name, "name")?);
                let start = a.start.ok_or("service action needs 'start'")?;
                if registry::key_exists(&path) {
                    registry::set(&path, "Start", "DWord", &start.into())?;
                }
            }
            "cmd" => {
                let r = process::cmd(need(&a.command, "command")?)?;
                if !r.output.is_empty() {
                    log(r.output);
                }
            }
            "powershell" => {
                let r = process::powershell(need(&a.command, "command")?)?;
                if r.code != 0 {
                    let mut msg = r.output.clone();
                    msg.truncate(300);
                    return Err(format!("PowerShell failed ({}): {msg}", r.code));
                }
                if !r.output.is_empty() {
                    log(r.output);
                }
            }
            other => return Err(format!("Unknown action type '{other}'")),
        }
    }
    Ok(())
}

pub struct Snapshot {
    pub idx: usize,
    pub want: bool,
    regs: Vec<(String, String, Option<registry::Raw>)>,
    exact: bool,
}

pub fn snapshot(idx: usize, t: &Tweak, want: bool) -> Snapshot {
    let mut regs = vec![];
    let mut exact = true;
    for s in if want { &t.apply } else { &t.revert } {
        let (path, name) = match s.kind.to_ascii_lowercase().as_str() {
            "registry" | "registrydelete" => (
                s.path.clone().unwrap_or_default(),
                s.name.clone().unwrap_or_default(),
            ),
            "service" => (
                service_key(s.name.as_deref().unwrap_or("")),
                "Start".to_string(),
            ),
            _ => {
                exact = false;
                continue;
            }
        };
        let raw = registry::get_raw(&path, &name);
        regs.push((path, name, raw));
    }
    Snapshot {
        idx,
        want,
        regs,
        exact,
    }
}

pub fn restore(t: &Tweak, snap: &Snapshot) -> Result<(), String> {
    if !snap.exact {
        return set(t, !snap.want, false, &mut |_| {});
    }
    for (path, name, raw) in snap.regs.iter().rev() {
        match raw {
            Some(r) => registry::set_raw(path, name, r)?,
            None => registry::delete_value(path, name)?,
        }
    }
    Ok(())
}

pub fn needs_network(t: &Tweak, on: bool) -> bool {
    (if on { &t.apply } else { &t.revert }).iter().any(|s| {
        s.command.as_deref().is_some_and(|c| {
            let c = c.to_ascii_lowercase();
            c.contains("winget install") || c.contains("winget upgrade")
        })
    })
}

pub fn set(t: &Tweak, on: bool, explorer: bool, log: &mut dyn FnMut(String)) -> Result<(), String> {
    if !on && !t.can_revert {
        return Err(format!("'{}' can't be reverted from here.", t.name));
    }
    log(format!(
        "{}: {}",
        if on { "Applying" } else { "Reverting" },
        t.name
    ));
    run_steps(if on { &t.apply } else { &t.revert }, log)?;
    if explorer && t.restart_explorer {
        restart_explorer();
    }
    Ok(())
}

fn explorer_running() -> bool {
    process::run("tasklist", &["/FI", "IMAGENAME eq explorer.exe", "/NH"])
        .map(|r| r.output.to_ascii_lowercase().contains("explorer.exe"))
        .unwrap_or(true)
}

pub fn restart_explorer() {
    let _ = process::run("taskkill", &["/F", "/IM", "explorer.exe"]);
    std::thread::sleep(std::time::Duration::from_millis(2500));
    if !explorer_running() {
        let _ = std::process::Command::new("explorer.exe").spawn();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn expands_env() {
        std::env::set_var("SPLURE_T", "x");
        assert_eq!(super::expand_env("%SPLURE_T%\\a%NOPE_Q%"), "x\\a%NOPE_Q%");
    }
}
