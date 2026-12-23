//! Runs playbook steps. Steps marked `runas: "ti"` run inside a second copy of
//! this exe started by MinSudo as TrustedInstaller (`--run-steps`), because the
//! protected parts of Windows (Defender, many service keys) refuse plain admins.
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::data::Step;
use crate::engine::process::{self, last_line};
use crate::engine::tweaks::run_steps;

/// Where the running playbook's files are. Passed to steps as environment variables.
#[derive(Clone, Serialize, Deserialize)]
pub struct RunEnv {
    /// Folder of scripts. Steps use it as %APEX_EXE%.
    pub exe_dir: PathBuf,
    /// The playbook folder, as %APEX_PLAYBOOK%.
    pub playbook_dir: PathBuf,
    /// The Apex exe being installed by the `installApex` step.
    pub self_exe: PathBuf,
}

impl RunEnv {
    pub fn apply(&self) {
        // Many steps name their script without a path (`.\DefenderOFF.ps1`, `UPDHEALTH.bat`).
        let _ = std::env::set_current_dir(&self.exe_dir);
        std::env::set_var("APEX_EXE", &self.exe_dir);
        std::env::set_var("APEX_PLAYBOOK", &self.playbook_dir);
        std::env::set_var("APEX_SELF", &self.self_exe);
    }
}

#[derive(Serialize, Deserialize)]
struct Job {
    steps: Vec<Step>,
    env: RunEnv,
    sid: String,
    /// The signed-in user's folders; a TrustedInstaller process sees SYSTEM's.
    user_env: Vec<(String, String)>,
}

const INSTALL_APEX: &str = r#"$ErrorActionPreference = 'Stop'
$src = $env:APEX_SELF
$dst = Join-Path $env:ProgramFiles 'Splure OS Apex'
$exe = Join-Path $dst 'SplureOSApex.exe'
New-Item $dst -ItemType Directory -Force | Out-Null
if ($src -and ((Resolve-Path $src).Path -ne $exe)) { Copy-Item $src $exe -Force }
$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut((Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Splure OS Apex.lnk'))
$lnk.TargetPath = $exe
$lnk.WorkingDirectory = $dst
$lnk.Description = 'Splure OS Apex'
$lnk.Save()
$key = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SplureOSApex'
New-Item $key -Force | Out-Null
Set-ItemProperty $key DisplayName 'Splure OS Apex'
Set-ItemProperty $key Publisher 'Splure'
Set-ItemProperty $key DisplayIcon $exe
Set-ItemProperty $key InstallLocation $dst
Set-ItemProperty $key UninstallString "powershell.exe -NoProfile -ExecutionPolicy Bypass -Command `"Remove-Item -LiteralPath '$dst' -Recurse -Force; Remove-Item -LiteralPath '$($lnk.FullName)' -Force; Remove-Item -LiteralPath '$key' -Force`""
Set-ItemProperty $key NoModify 1 -Type DWord
Set-ItemProperty $key NoRepair 1 -Type DWord
"#;

fn is_ti(s: &Step) -> bool {
    s.runas.as_deref().is_some_and(|r| r.eq_ignore_ascii_case("ti"))
}

/// Points HKCU at the signed-in user's hive. Needed inside the TrustedInstaller
/// process, where HKCU is SYSTEM's.
fn for_user(s: &Step, sid: &str) -> Step {
    let mut s = s.clone();
    let hive = format!(r"HKU\{sid}\");
    let fix_path = |p: &str| -> String {
        for pre in [r"HKCU\", r"HKEY_CURRENT_USER\"] {
            if p.len() >= pre.len() && p[..pre.len()].eq_ignore_ascii_case(pre) {
                return format!("{hive}{}", &p[pre.len()..]);
            }
        }
        p.to_string()
    };
    if let Some(p) = &s.path {
        s.path = Some(fix_path(p));
    }
    if let Some(c) = &s.command {
        let mut c = c.clone();
        for (from, to) in [
            (r"HKCU:\", format!(r"Registry::HKEY_USERS\{sid}\")),
            (r"HKCU:", format!(r"Registry::HKEY_USERS\{sid}")),
            (r"HKEY_CURRENT_USER\", hive.clone()),
            (r"HKCU\", hive.clone()),
        ] {
            c = replace_ci(&c, from, &to);
        }
        s.command = Some(c);
    }
    s
}

fn replace_ci(text: &str, from: &str, to: &str) -> String {
    let (lt, lf) = (text.to_ascii_lowercase(), from.to_ascii_lowercase());
    let mut out = String::new();
    let mut i = 0;
    while let Some(p) = lt[i..].find(&lf) {
        out.push_str(&text[i..i + p]);
        out.push_str(to);
        i += p + from.len();
    }
    out.push_str(&text[i..]);
    out
}

/// True for steps that stop or restart Explorer.
fn restarts_explorer(s: &Step) -> bool {
    let Some(c) = &s.command else { return false };
    let l = c.to_ascii_lowercase();
    let t = l.trim();
    (l.contains("taskkill") && l.contains("explorer.exe"))
        || (l.contains("stop-process") && l.contains("explorer"))
        || t == "start \"\" \"explorer.exe\""
        || t == "start explorer.exe"
        || t == "start explorer"
}

const CARRY_ON: &str = "$ErrorActionPreference='Continue'; ";

/// `taskkill /IM explorer.exe /T` also kills everything started from Explorer, which includes
/// this installer (and the TrustedInstaller helper it started) when the app was opened from a
/// folder. Dropping `/T` keeps the Explorer restart but leaves the installer running.
fn prepare(s: &Step) -> Step {
    let mut s = s.clone();
    // PowerShell doesn't expand %VAR% the way cmd does, but the playbook relies on it
    // (for example Remove-Item '%windir%\...'), so expand known variables first.
    if s.kind.eq_ignore_ascii_case("powershell") {
        // Playbook scripts expect PowerShell's normal "report the error and carry on". Our
        // runner stops at the first error, which ended app removal at the first app that failed.
        s.command = s.command.as_deref().map(|c| format!("{CARRY_ON}{}", expand_env(c, |k| std::env::var(k).ok())));
    }
    if let Some(c) = s.command.clone() {
        let lower = c.to_ascii_lowercase();
        if lower.trim() == "gpupdate.exe" || lower.trim() == "gpupdate" {
            // Plain gpupdate can stop to ask whether to sign out, and a "yes" ends the session.
            s.command = Some("echo N| gpupdate.exe /Target:Computer /Wait:0".into());
        }
        if lower.contains("taskkill") && lower.contains("explorer.exe") {
            s.command = Some(c.replace(" /T", "").replace(" /t", ""));
        }
    }
    s
}

/// Replaces `%NAME%` with the variable's value when it exists; anything else is left alone.
fn expand_env(text: &str, get: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) if j > 0 && after[..j].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')')) => match get(&after[..j]) {
                Some(v) => {
                    out.push_str(&v);
                    rest = &after[j + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// True only when Windows reports a desktop case and no battery. Steps marked `desktopOnly` can
/// freeze or break a laptop, so they are skipped in every other case, including "don't know".
/// There is no option to turn this off.
pub fn is_desktop() -> bool {
    static KIND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KIND.get_or_init(|| process::powershell(DETECT_PC_KIND).is_ok_and(|r| last_line(&r.output) == "Desktop"))
}

/// Includes the helper itself, so it works before the playbook is extracted and for other playbooks.
const DETECT_PC_KIND: &str = concat!(include_str!("../playbook/Executables/ApexCommon.ps1"), "\nGet-PcKind -CheckBattery");

fn step_label(s: &Step) -> String {
    let text = match (&s.name, &s.path) {
        (Some(name), Some(path)) => format!("{}\\{name}", path.rsplit('\\').next().unwrap_or("")),
        _ => s.name.as_ref().or(s.command.as_ref()).or(s.path.as_ref()).unwrap_or(&s.kind).replace('\n', " "),
    };
    text.chars().take(70).collect()
}

/// Splits off the steps this PC must not run. Returns the rest and the labels of the skipped ones.
fn without_desktop_only(steps: &[Step], desktop: impl Fn() -> bool) -> (Vec<&Step>, Vec<String>) {
    if !steps.iter().any(|s| s.desktop_only) || desktop() {
        return (steps.iter().collect(), vec![]);
    }
    let (skip, keep): (Vec<&Step>, Vec<&Step>) = steps.iter().partition(|s| s.desktop_only);
    (keep, skip.into_iter().map(step_label).collect())
}

/// Restarts Windows a minute after an install, which a "shutdown /a" can cancel.
pub fn restart_soon() -> bool {
    process::cmd("shutdown /r /t 60 /c \"Splure OS setup finished. Windows restarts to apply it.\"").is_ok_and(|r| r.code == 0)
}

/// Runs steps in this process. Errors are logged and skipped unless the step is `halt`.
fn run_local(steps: &[Step], log: &mut dyn FnMut(String)) -> Result<(), String> {
    let (steps, skipped) = without_desktop_only(steps, is_desktop);
    if !skipped.is_empty() {
        log(format!("  skipped {} steps that are only safe on desktop PCs: {}", skipped.len(), skipped.join(", ")));
    }
    for s in steps {
        let kind = s.kind.to_ascii_lowercase();
        let res = match kind.as_str() {
            "status" => {
                log(s.command.clone().unwrap_or_default());
                Ok(())
            }
            "installapex" => process::powershell(INSTALL_APEX).and_then(|r| {
                if r.code == 0 {
                    Ok(())
                } else {
                    Err(r.output)
                }
            }),
            _ if restarts_explorer(s) => {
                // Killing Explorer ends everything it started, and the restart that follows
                // is covered by restarting Windows at the end.
                log("  skipped (Explorer restart): applied when Windows restarts".into());
                Ok(())
            }
            _ => run_steps(&[prepare(s)], &mut |_| {}),
        };
        if let Err(e) = res {
            if s.halt {
                return Err(e);
            }
            let what = s.command.as_deref().or(s.path.as_deref()).or(s.name.as_deref()).unwrap_or(&s.kind);
            let mut what: String = what.chars().take(70).collect();
            what = what.replace('\n', " ");
            log(format!("  skipped ({}): {what}", e.lines().next().unwrap_or("error")));
        }
    }
    Ok(())
}

fn minsudo(env: &RunEnv) -> Option<PathBuf> {
    let data = std::env::var_os("SPLURE_APEX_DATA").map(PathBuf::from)?;
    let p = data.join("Tools").join("MinSudo.exe");
    if p.exists() {
        return Some(p);
    }
    let q = env.exe_dir.join("MinSudo.exe");
    q.exists().then_some(q)
}

fn user_sid() -> String {
    process::powershell("[System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value")
        .map(|r| r.output.trim().to_string())
        .unwrap_or_default()
}

fn run_ti(steps: &[Step], env: &RunEnv, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let sid = user_sid();
    if sid.is_empty() {
        return Err("Couldn't find your user account".into());
    }
    let tool = minsudo(env).ok_or("MinSudo.exe is missing, so TrustedInstaller steps can't run")?;
    let tmp = std::env::temp_dir();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let (job_path, log_path) = (tmp.join(format!("apex-job-{stamp}.json")), tmp.join(format!("apex-job-{stamp}.log")));
    let user_env = ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "USERNAME", "TEMP", "TMP"]
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    let job = Job { steps: steps.to_vec(), env: env.clone(), sid, user_env };
    std::fs::write(&job_path, serde_json::to_string(&job).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(tool);
    c.args(["--TrustedInstaller", "--NoLogo"]).arg(&me).arg("--run-steps").arg(&job_path).arg(&log_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0100_0000);
    }
    // Detach from the job of whatever started us, so nothing that ends that job ends the helper.
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(_) => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000);
            }
            c.spawn().map_err(|e| e.to_string())?
        }
    };
    // Show the helper's lines as they appear, so a long batch isn't silent.
    let mut shown = 0usize;
    let mut tail = |log: &mut dyn FnMut(String)| {
        if let Ok(text) = std::fs::read_to_string(&log_path) {
            let lines: Vec<&str> = text.lines().collect();
            for l in lines.iter().skip(shown) {
                log((*l).to_string());
            }
            shown = lines.len();
        }
    };
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(st) => break st,
            None => {
                tail(log);
                std::thread::sleep(std::time::Duration::from_millis(700));
            }
        }
    };
    tail(log);
    let _ = std::fs::remove_file(&job_path);
    let _ = std::fs::remove_file(&log_path);
    if status.success() {
        Ok(())
    } else {
        Err("A TrustedInstaller step failed. See the log above.".into())
    }
}

/// Runs one stage's steps, grouping neighbours that need the same privilege.
pub fn run_stage(steps: &[Step], env: &RunEnv, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let mut i = 0;
    while i < steps.len() {
        let ti = is_ti(&steps[i]);
        let mut j = i;
        while j < steps.len() && is_ti(&steps[j]) == ti {
            j += 1;
        }
        if ti {
            run_ti(&steps[i..j], env, log)?;
        } else {
            run_local(&steps[i..j], log)?;
        }
        i = j;
    }
    Ok(())
}

/// What the full-screen setup screen shows.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub stage: String,
    /// 0.0 to 1.0
    pub fraction: f32,
    /// The install is over, successfully unless `error` is set.
    pub ended: bool,
    pub error: Option<String>,
}

impl Progress {
    /// Written whole and then renamed, so the screen never reads half a file.
    fn save(&self, p: &Path) {
        let tmp = p.with_extension("tmp");
        if serde_json::to_string(self).is_ok_and(|t| std::fs::write(&tmp, t).is_ok()) {
            let _ = std::fs::rename(&tmp, p);
        }
    }
    pub fn load(p: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
    }
}

/// Logs, resume state and progress of the first sign-in install.
pub fn setup_dir() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("SplureOSApex")
}

/// `--install-playbook <playbook folder> <comma separated option ids>`: used by the
/// run.cmd that the ISO builder puts on the installation media. The install itself runs in a
/// second, windowless copy of this exe (APEX_HEADLESS=1), so closing the screen, or the screen
/// hanging, can't stop it.
fn install_cli(args: &[String]) -> i32 {
    if std::env::var_os("APEX_HEADLESS").is_some() {
        let file = setup_dir().join("progress.json");
        return install_core(args, &|p| p.save(&file));
    }
    if SetupState::load(&setup_dir().join("state.json")).finished {
        remove_setup_tasks();
        return 0;
    }
    crate::setup_screen::run(args)
}

fn remove_setup_tasks() {
    for t in ["Splure OS Apex Resume", "Splure OS Apex Setup"] {
        let _ = process::cmd(&format!("schtasks /Delete /TN \"{t}\" /F"));
    }
}

/// Waits for the desktop, remembers which stages finished (so a crash or restart resumes
/// instead of starting over), and restarts Windows when done.
pub fn install_core(args: &[String], progress: &dyn Fn(Progress)) -> i32 {
    let (Some(dir), Some(ids)) = (args.get(2), args.get(3)) else { return 2 };
    let dir = PathBuf::from(dir);
    let base = setup_dir();
    let log_path = base.join("install.log");
    let state_path = base.join("state.json");
    let _ = std::fs::create_dir_all(&base);
    let say = |l: &str| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(&log_path) {
            let _ = writeln!(f, "{l}");
        }
    };
    let mut state = SetupState::load(&state_path);
    if state.finished {
        say("Already finished earlier; nothing to do");
        progress(Progress { stage: "Splure OS is already set up".into(), fraction: 1.0, ended: true, error: None });
        return 0;
    }
    state.attempts += 1;
    if state.attempts > MAX_ATTEMPTS {
        say("Stopped: setup was interrupted too many times without finishing");
        progress(Progress { stage: String::new(), fraction: 0.0, ended: true, error: Some("Setup was interrupted too many times.".into()) });
        return 1;
    }
    state.save(&state_path);
    say(&format!("Started (attempt {} of {MAX_ATTEMPTS}, {} stages already done)", state.attempts, state.done.len()));
    progress(Progress { stage: "Getting ready".into(), fraction: 0.0, ended: false, error: None });
    wait_for_desktop(&say);
    let state = std::cell::RefCell::new(state);
    let current = std::cell::RefCell::new(String::new());
    let done_steps = std::cell::Cell::new(0usize);
    let res = (|| -> Result<(), String> {
        let json = std::fs::read_to_string(dir.join("playbook.json")).map_err(|e| e.to_string())?;
        let m = apex_wizard::parse::<Step>(&json)?;
        let selected: std::collections::HashSet<String> = ids.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
        let total = apex_wizard::step_count(&m, &selected).max(1);
        let env = RunEnv { exe_dir: dir.join("Executables"), playbook_dir: dir.clone(), self_exe: std::env::current_exe().map_err(|e| e.to_string())? };
        env.apply();
        apex_wizard::run(
            &m,
            &selected,
            |steps| {
                let name = current.borrow().clone();
                let n = steps.len();
                if state.borrow().done.contains(&name) {
                    say(&format!("== {name} (already done)"));
                    done_steps.set(done_steps.get() + n);
                    return Ok(());
                }
                say(&format!("== {name}"));
                let start = done_steps.get();
                let lines = std::cell::Cell::new(0usize);
                let show = |extra: usize| {
                    let inside = extra.min(n * 9 / 10);
                    progress(Progress { stage: name.clone(), fraction: ((start + inside) as f32 / total as f32).min(0.99), ended: false, error: None });
                };
                show(0);
                run_stage(steps, &env, &mut |l| {
                    say(&l);
                    lines.set(lines.get() + 1);
                    show(lines.get());
                })?;
                done_steps.set(start + n);
                let mut st = state.borrow_mut();
                st.done.push(name);
                st.save(&state_path);
                Ok(())
            },
            |name| *current.borrow_mut() = name.to_string(),
        )
    })();
    match &res {
        Err(e) => {
            say(&format!("Stopped: {e}"));
            progress(Progress { stage: String::new(), fraction: 0.0, ended: true, error: Some(e.clone()) });
        }
        Ok(()) => {
            let mut st = state.borrow_mut();
            st.finished = true;
            st.save(&state_path);
            remove_setup_tasks();
            say("Finished. Restarting Windows in 60 seconds to apply everything (shutdown /a cancels).");
            restart_soon();
            progress(Progress { stage: "Restarting Windows".into(), fraction: 1.0, ended: true, error: None });
        }
    }
    i32::from(res.is_err())
}

const MAX_ATTEMPTS: u32 = 3;

/// Which stages of a first-boot install are done, so an interrupted run can resume.
#[derive(Default, Serialize, Deserialize)]
struct SetupState {
    attempts: u32,
    finished: bool,
    done: Vec<String>,
}

impl SetupState {
    fn load(p: &Path) -> Self {
        std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    fn save(&self, p: &Path) {
        if let Ok(t) = serde_json::to_string(self) {
            let _ = std::fs::write(p, t);
        }
    }
}

/// First sign-in: let Windows finish drawing the desktop and its own first-run work before
/// changing anything.
fn wait_for_desktop(say: &dyn Fn(&str)) {
    for _ in 0..90 {
        let up = process::cmd("tasklist /FI \"IMAGENAME eq explorer.exe\" /NH").map(|r| r.output.to_ascii_lowercase().contains("explorer.exe")).unwrap_or(true);
        if up {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    say("Desktop is up; waiting 30 seconds for Windows to settle");
    std::thread::sleep(std::time::Duration::from_secs(30));
}

/// Command-line modes. Returns an exit code when the arguments were one of ours.
///   --run-steps <job.json> <log.txt>   (started by MinSudo as TrustedInstaller)
pub fn cli(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) == Some("--install-playbook") {
        return Some(install_cli(args));
    }
    if args.get(1).map(String::as_str) != Some("--run-steps") {
        return None;
    }
    let (job, logp) = (args.get(2)?, args.get(3)?);
    let say = |l: &str| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(Path::new(logp)) {
            let _ = writeln!(f, "{l}");
        }
    };
    let code = (|| -> Result<(), String> {
        let job: Job = serde_json::from_str(&std::fs::read_to_string(job).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        for (k, v) in &job.user_env {
            std::env::set_var(k, v);
        }
        job.env.apply();
        for s in job.steps.iter().map(|s| for_user(s, &job.sid)) {
            let what = s.command.as_deref().or(s.path.as_deref()).or(s.name.as_deref()).unwrap_or(&s.kind);
            say(&format!("  > {}", what.chars().take(80).collect::<String>().replace('\n', " ")));
            run_local(std::slice::from_ref(&s), &mut |l| say(&l))?;
        }
        Ok(())
    })();
    if let Err(e) = &code {
        say(&format!("Stopped: {e}"));
    }
    Some(if code.is_ok() { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_unpin_script_is_in_the_playbook_and_the_tweak() {
        let script = include_str!("../tools/unpin_edge.ps1").replace("\r\n", "\n");
        let script = script.trim();
        let m = apex_wizard::parse::<Step>(crate::bundled_playbook::PLAYBOOK_JSON).unwrap();
        let stage = m.stages.iter().find(|s| s.name == "Remove Edge").unwrap();
        let last = stage.steps.last().unwrap();
        assert_eq!(last.command.as_deref(), Some(script));
        assert!(!restarts_explorer(last), "the step must not be skipped");
        assert_eq!(prepare(last).command, Some(format!("{CARRY_ON}{script}")));
        let tweaks: serde_json::Value = serde_json::from_str(include_str!("../data/tweaks.json").trim_start_matches('\u{feff}')).unwrap();
        let edge = tweaks.as_array().unwrap().iter().find(|t| t["id"] == "edge-remove").unwrap();
        assert!(edge["apply"].as_array().unwrap().last().unwrap()["command"].as_str().unwrap().ends_with(script));
    }

    fn step(kind: &str, path: Option<&str>, cmd: Option<&str>) -> Step {
        Step { kind: kind.into(), path: path.map(Into::into), command: cmd.map(Into::into), ..Default::default() }
    }

    #[test]
    fn explorer_restarts_are_recognised() {
        assert!(restarts_explorer(&step("cmd", None, Some(r#"taskkill /F /IM "explorer.exe" /T"#))));
        assert!(restarts_explorer(&step("cmd", None, Some(r#"start "" "explorer.exe""#))));
        assert!(restarts_explorer(&step("powershell", None, Some("Stop-Process -Name explorer -Force"))));
        assert!(!restarts_explorer(&step("powershell", None, Some("Get-Process explorer"))));
        assert!(!restarts_explorer(&step("cmd", None, Some("taskkill /F /IM msedge.exe"))));
    }

    #[test]
    fn hardware_tweaks_are_for_desktops_only() {
        let m = apex_wizard::parse::<Step>(crate::bundled_playbook::PLAYBOOK_JSON).unwrap();
        let risky = [
            // Graphics, timers and devices
            "HwSchMode", "OverlayTestMode", "TdrDelay", "WarpSupportsResourceResidency", "disabledynamictick", "DeviceTweaks.ps1", "amdfendr",
            // Power
            "powercfg -duplicatescheme", "powercfg -setactive", "CoalescingTimerInterval", "GpuEnergyDrv", "PdcActivationDisabled",
            // Priorities, services and memory
            "CpuPriorityClass", "IoPriority", "Win32PrioritySeparation", "SvcHostSplit", "Segment Heap", "Disable-MMAgent", "SystemResponsiveness",
        ];
        let steps: Vec<&Step> = m.stages.iter().flat_map(|s| &s.steps).collect();
        for word in risky {
            let hits: Vec<_> = steps
                .iter()
                .filter(|s| s.name.as_deref().unwrap_or("").contains(word) || s.command.as_deref().unwrap_or("").contains(word))
                // Discord's priority is an ordinary per-app setting.
                .filter(|s| !s.command.as_deref().unwrap_or("").contains("Discord.exe"))
                .collect();
            assert!(!hits.is_empty(), "{word} is gone from the playbook");
            assert!(hits.iter().all(|s| s.desktop_only), "{word} would run on laptops");
        }
        assert_eq!(steps.iter().filter(|s| s.desktop_only).count(), 92);
    }

    #[test]
    fn laptops_never_get_desktop_only_steps() {
        let risky = Step { desktop_only: true, ..step("registry", Some(r"HKLM\SYSTEM\Example"), None) };
        let steps = [step("cmd", None, Some("safe")), Step { name: Some("Value".into()), ..risky }];
        let (keep, skipped) = without_desktop_only(&steps, || false);
        assert_eq!((keep.len(), skipped), (1, vec![r"Example\Value".to_string()]));
        assert_eq!(keep[0].command.as_deref(), Some("safe"));
        let (keep, skipped) = without_desktop_only(&steps, || true);
        assert_eq!((keep.len(), skipped.len()), (2, 0));
        // When the PC can't be identified, the steps are skipped. PowerShell is missing here, or reports no case type.
        if !cfg!(windows) {
            assert!(!is_desktop());
        }
        // PowerShell takes at most 32,767 characters, and the script grows 8/3 times when encoded.
        assert!(DETECT_PC_KIND.len() < 11_000, "{}", DETECT_PC_KIND.len());
    }

    #[test]
    fn removing_edge_keeps_webview2_and_its_updater() {
        let m = apex_wizard::parse::<Step>(crate::bundled_playbook::PLAYBOOK_JSON).unwrap();
        let stage = m.stages.iter().find(|s| s.name == "Remove Edge").unwrap();
        for c in stage.steps.iter().filter_map(|s| s.command.as_deref()).map(str::to_ascii_lowercase) {
            let deletes = ["remove-item", "sc delete", "schtasks /delete", "unregister-scheduledtask", "deleteonrestart"].iter().any(|w| c.contains(w));
            assert!(!(deletes && (c.contains("edgeupdate") || c.contains("edgecore") || c.contains("webview"))), "{c}");
            assert!(!c.contains("-action runtime") && !c.contains("-action updater") && !c.contains("msedgewebview2") && !c.contains("tasks\\microsoftedge"), "{c}");
        }
    }

    #[test]
    fn progress_round_trips() {
        let f = std::env::temp_dir().join("apex-progress-test.json");
        for p in [
            Progress { stage: "A".into(), fraction: 0.5, ended: false, error: None },
            Progress { stage: "B".into(), fraction: 1.0, ended: true, error: None },
            Progress { stage: "".into(), fraction: 0.0, ended: true, error: Some("why".into()) },
        ] {
            p.save(&f);
            assert_eq!(Progress::load(&f), Some(p));
        }
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn setup_state_round_trips() {
        let p = std::env::temp_dir().join("apex-state-test.json");
        let mut s = SetupState::default();
        s.attempts = 2;
        s.done.push("Registry Tweaks".into());
        s.save(&p);
        let l = SetupState::load(&p);
        assert!(l.attempts == 2 && l.done == ["Registry Tweaks"] && !l.finished);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn expands_known_percent_variables() {
        let get = |k: &str| (k == "windir").then(|| r"C:\Windows".to_string());
        assert_eq!(expand_env(r"Remove-Item '%windir%\x' 5 % 2 %nope% 100%", get), r"Remove-Item 'C:\Windows\x' 5 % 2 %nope% 100%");
    }

    #[test]
    fn explorer_restart_does_not_kill_the_installer() {
        let a = prepare(&step("cmd", None, Some(r#"taskkill /F /IM "explorer.exe" /T"#)));
        assert_eq!(a.command.as_deref(), Some(r#"taskkill /F /IM "explorer.exe""#));
        let b = prepare(&step("cmd", None, Some(r#"taskkill /F /IM "msedge.exe" /T"#)));
        assert!(b.command.unwrap().ends_with("/T"));
    }

    #[test]
    fn rewrites_current_user() {
        let s = for_user(&step("registry", Some(r"HKCU\Software\X"), None), "S-1-5-21-1");
        assert_eq!(s.path.as_deref(), Some(r"HKU\S-1-5-21-1\Software\X"));
        let s = for_user(&step("powershell", None, Some(r"Set-ItemProperty 'HKCU:\Software\X' a 1; reg add HKCU\Y")), "S-1");
        let c = s.command.unwrap();
        assert!(c.contains(r"Registry::HKEY_USERS\S-1\Software\X"));
        assert!(c.contains(r"reg add HKU\S-1\Y"));
        let s = for_user(&step("registry", Some(r"HKLM\Software\X"), None), "S-1");
        assert_eq!(s.path.as_deref(), Some(r"HKLM\Software\X"));
    }

    #[test]
    fn groups_by_privilege_and_serializes() {
        let mut a = step("cmd", None, Some("x"));
        a.runas = Some("ti".into());
        let j = serde_json::to_string(&a).unwrap();
        assert!(j.contains(r#""runas":"ti""#));
        assert!(is_ti(&a) && !is_ti(&step("cmd", None, Some("y"))));
        let b: Step = serde_json::from_str(&j).unwrap();
        assert_eq!(b.runas.as_deref(), Some("ti"));
    }
}
