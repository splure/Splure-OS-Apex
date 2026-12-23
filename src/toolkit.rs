//! The Toolkit page: install the Splure OS playbook, build an ISO and choose the
//! Windows Update mode. All original Apex code. The page is drawn by the
//! Maintenance-style action rows in `ui/pages.rs`; this module holds the state
//! and does the work on background threads.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use apex_iso::{Edition, IsoJob};
use apex_wizard::{Check, HostFacts, Manifest, OptionKind};
use eframe::egui::Context;

use crate::data::Step;
use crate::engine::process;
use crate::engine::registry::{self, RegData};
use crate::engine::tweaks::run_steps;
use crate::playbook_run::{run_stage, RunEnv};

/// First `Item::Action` index used by Toolkit rows (Maintenance uses 0..5).
pub const BASE: usize = 100;

const AU: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";

#[derive(Default)]
struct Shared {
    log: Vec<String>,
    busy: bool,
    editions: Option<Result<Vec<Edition>, String>>,
    facts: Option<HostFacts>,
    desktop: Option<bool>,
}

struct Loaded {
    dir: PathBuf,
    exe_dir: PathBuf,
    builtin: bool,
    m: Manifest<Step>,
}

#[derive(Clone, Copy)]
enum Row {
    Intro,
    Checks,
    /// (option page, item)
    Opt(usize, usize),
    Install,
    IsoSource,
    IsoEdition,
    IsoSetup,
    IsoContents,
    IsoBuild,
    UpdateMode,
}

pub struct Toolkit {
    ctx: Context,
    shared: Arc<Mutex<Shared>>,
    pb: Option<Loaded>,
    selected: HashSet<String>,
    checks: Vec<Check>,
    checked: bool,
    /// Whether this is a desktop PC, once that is known.
    desktop: Option<bool>,
    iso: IsoJob,
    editions: Vec<Edition>,
    edition_pos: usize,
    bloat: bool,
    include_os: bool,
    update_mode: usize,
}

pub struct Button {
    pub label: String,
    pub primary: bool,
    pub enabled: bool,
}

fn btn(label: impl Into<String>, primary: bool, enabled: bool) -> Button {
    Button { label: label.into(), primary, enabled }
}

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

#[cfg(windows)]
fn pick_file(title: &str, name: &str, exts: &[&str]) -> Option<String> {
    rfd::FileDialog::new().set_title(title).add_filter(name, exts).pick_file().map(|p| p.display().to_string())
}
#[cfg(not(windows))]
fn pick_file(_: &str, _: &str, _: &[&str]) -> Option<String> {
    None
}
#[cfg(windows)]
fn pick_folder(title: &str) -> Option<String> {
    rfd::FileDialog::new().set_title(title).pick_folder().map(|p| p.display().to_string())
}
#[cfg(not(windows))]
fn pick_folder(_: &str) -> Option<String> {
    None
}
#[cfg(windows)]
fn save_iso() -> Option<String> {
    rfd::FileDialog::new().set_title("Save the ISO as").add_filter("ISO image", &["iso"]).set_file_name("SplureOS.iso").save_file().map(|p| p.display().to_string())
}
#[cfg(not(windows))]
fn save_iso() -> Option<String> {
    None
}

fn read_update_mode() -> usize {
    let num = |path: &str, n: &str| match registry::get(path, n) {
        Some(RegData::Dword(v)) => Some(v),
        _ => None,
    };
    if num(&format!(r"{AU}\AU"), "NoAutoUpdate") == Some(1) {
        2
    } else if num(AU, "DeferFeatureUpdates") == Some(1) {
        1
    } else {
        0
    }
}

fn reg(path: &str, name: &str, v: u32) -> Step {
    Step {
        kind: "registry".into(),
        path: Some(path.into()),
        name: Some(name.into()),
        value_kind: Some("DWord".into()),
        value: Some(v.into()),
        ..Default::default()
    }
}

fn unreg(path: &str, name: &str) -> Step {
    Step { kind: "registrydelete".into(), path: Some(path.into()), name: Some(name.into()), ..Default::default() }
}

/// Steps for Windows Update mode 0 Normal, 1 Security only, 2 Paused.
fn update_steps(mode: usize) -> Vec<Step> {
    let au = format!(r"{AU}\AU");
    let mut v = vec![
        unreg(&au, "NoAutoUpdate"),
        unreg(AU, "DeferFeatureUpdates"),
        unreg(AU, "DeferFeatureUpdatesPeriodInDays"),
        unreg(AU, "DeferQualityUpdates"),
        unreg(AU, "DeferQualityUpdatesPeriodInDays"),
    ];
    match mode {
        0 => {}
        1 => {
            v.push(reg(AU, "DeferFeatureUpdates", 1));
            v.push(reg(AU, "DeferFeatureUpdatesPeriodInDays", 365));
            v.push(reg(AU, "DeferQualityUpdates", 1));
            v.push(reg(AU, "DeferQualityUpdatesPeriodInDays", 4));
        }
        _ => v.push(reg(&au, "NoAutoUpdate", 1)),
    }
    v
}

fn ps_bool(script: &str) -> Option<bool> {
    process::powershell(script).ok().map(|r| r.output.lines().last().unwrap_or("").trim().eq_ignore_ascii_case("true"))
}

/// Names of other antivirus programs. Windows can keep listing one after it was uninstalled,
/// so an entry only counts while one of its program files exists. Defender is recognised by
/// its id, since its name depends on the language of Windows.
const FIND_ANTIVIRUS: &str = r#"$defender = 'D68DDC3A-831F-4FAE-9E44-DA132C1ACF46'
$found = Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct | Where-Object {
  if ("$($_.instanceGuid)" -like "*$defender*" -or $_.displayName -match 'Windows Defender|Microsoft Defender') { return $false }
  $files = $_.pathToSignedProductExe, $_.pathToSignedReportingExe | Where-Object { $_ } |
    ForEach-Object { [Environment]::ExpandEnvironmentVariables($_) -replace '^"([^"]+)".*$', '$1' }
  -not $files -or @($files | Where-Object { Test-Path -LiteralPath $_ -ErrorAction SilentlyContinue }).Count -gt 0
}
($found.displayName | Select-Object -Unique) -join ', '"#;

fn host_facts() -> HostFacts {
    let build = match registry::get(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild") {
        Some(RegData::Text(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    };
    let is_admin = process::cmd("net session >nul 2>&1").map_or(false, |r| r.code == 0);
    // When a check can't run, assume the worst so the user sees it.
    let defender_realtime_on = process::powershell("(Get-MpComputerStatus).RealTimeProtectionEnabled")
        .map_or(true, |r| !r.output.trim().eq_ignore_ascii_case("false"));
    let third_party_av = process::powershell(FIND_ANTIVIRUS).ok().filter(|r| r.code == 0).map(|r| r.output.trim().to_string()).unwrap_or_default();
    let pending_reboot = ps_bool(r#"((Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending') -or (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired') -or (Test-Path "$env:SystemRoot\WinSxS\pending.xml"))"#).unwrap_or(false);
    let on_battery = ps_bool("(@(Get-CimInstance Win32_Battery | Where-Object { $_.BatteryStatus -eq 1 }).Count -gt 0)").unwrap_or(false);
    HostFacts { build, is_admin, defender_realtime_on, third_party_av, pending_reboot, on_battery, online: crate::engine::system::online() }
}

fn load_manifest(json: &str) -> Result<Manifest<Step>, String> {
    apex_wizard::parse::<Step>(json)
}

impl Toolkit {
    pub fn new(ctx: &Context) -> Self {
        let m = load_manifest(crate::bundled_playbook::PLAYBOOK_JSON).ok();
        let selected = m.as_ref().map(apex_wizard::default_selection).unwrap_or_default();
        let pb = m.map(|m| Loaded { dir: PathBuf::new(), exe_dir: PathBuf::new(), builtin: true, m });
        Self {
            ctx: ctx.clone(),
            shared: Arc::default(),
            pb,
            selected,
            checks: vec![],
            checked: false,
            desktop: None,
            iso: IsoJob {
                source_iso: String::new(),
                work_dir: std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + r"\ApexWork",
                output_iso: String::new(),
                edition_index: 0,
                local_account: Some("User".into()),
                bypass_hw_checks: false,
                computer_name: None,
                remove_appx: vec![],
                payload_dir: None,
                offline_registry: vec![],
            },
            editions: vec![],
            edition_pos: 0,
            bloat: false,
            include_os: true,
            update_mode: 0,
        }
    }

    /// Called when the page opens: reads the update policy and checks the PC once.
    pub fn refresh(&mut self) {
        self.update_mode = read_update_mode();
        if !self.checked && self.pb.is_some() && !self.busy() {
            self.checked = true;
            self.recheck();
        }
    }

    pub fn busy(&self) -> bool {
        self.shared.lock().map_or(false, |s| s.busy)
    }

    /// Moves finished work into state. Returns log lines to show.
    pub fn drain(&mut self) -> Vec<String> {
        let Ok(mut s) = self.shared.lock() else { return vec![] };
        let mut lines = std::mem::take(&mut s.log);
        if let Some(r) = s.editions.take() {
            match r {
                Ok(e) => {
                    self.edition_pos = e
                        .iter()
                        .position(|x| x.name.ends_with(" Pro"))
                        .unwrap_or(0);
                    self.editions = e;
                }
                Err(e) => {
                    self.editions.clear();
                    lines.push(format!("Couldn't read the ISO: {e}"));
                }
            }
        }
        if let Some(d) = s.desktop.take() {
            self.desktop = Some(d);
        }
        if let Some(f) = s.facts.take() {
            if let Some(p) = &self.pb {
                self.checks = apex_wizard::check(&p.m, &f);
            }
        }
        lines
    }

    fn say(&self, msg: impl Into<String>) {
        if let Ok(mut s) = self.shared.lock() {
            s.log.push(msg.into());
        }
        self.ctx.request_repaint();
    }

    fn spawn(&self, work: impl FnOnce(&Arc<Mutex<Shared>>, &Context) + Send + 'static) {
        if let Ok(mut s) = self.shared.lock() {
            if s.busy {
                return;
            }
            s.busy = true;
        }
        let shared = self.shared.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            work(&shared, &ctx);
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
            }
            ctx.request_repaint();
        });
    }

    // ---- rows -------------------------------------------------------------

    fn rows(&self) -> Vec<Row> {
        let mut v = vec![Row::Intro, Row::Checks];
        if let Some(p) = &self.pb {
            for (pi, page) in p.m.options.iter().enumerate() {
                for ii in 0..page.items.len() {
                    v.push(Row::Opt(pi, ii));
                }
            }
            v.push(Row::Install);
        }
        v.extend([Row::IsoSource, Row::IsoEdition, Row::IsoSetup, Row::IsoContents, Row::IsoBuild, Row::UpdateMode]);
        v
    }

    pub fn row_count(&self) -> usize {
        self.rows().len()
    }

    /// A section heading drawn above this row, if one starts here.
    pub fn group_before(&self, i: usize) -> Option<String> {
        match *self.rows().get(i)? {
            Row::Intro => Some("Install Splure OS".to_string()),
            Row::Opt(p, 0) => {
                let t = &self.pb.as_ref()?.m.options.get(p)?.title;
                Some(t.split(" - ").next().unwrap_or(t).trim().to_string())
            }
            Row::IsoSource => Some("ISO builder".to_string()),
            Row::UpdateMode => Some("Windows Update".to_string()),
            _ => None,
        }
    }

    fn steps_selected(&self) -> usize {
        self.pb.as_ref().map_or(0, |p| apex_wizard::step_count(&p.m, &self.selected))
    }

    /// Selected steps that only run on desktop PCs.
    fn desktop_only_selected(&self) -> usize {
        let Some(p) = &self.pb else { return 0 };
        let on = p.m.stages.iter().filter(|s| s.option.as_ref().map_or(true, |o| self.selected.contains(o)));
        on.flat_map(|s| &s.steps).filter(|s| s.desktop_only).count()
    }

    pub fn text(&self, i: usize) -> (String, String) {
        let t = |a: &str, b: String| (a.to_string(), b);
        let rows = self.rows();
        let Some(&row) = rows.get(i) else { return (String::new(), String::new()) };
        match row {
            Row::Intro => match &self.pb {
                Some(p) if p.builtin => (
                    format!("{} {}", p.m.name, p.m.version),
                    "Applies Splure OS to this PC: privacy and performance tweaks, plus optional debloating and look changes. Choose your options below, then press Install. A restore point is created first.".into(),
                ),
                Some(p) => (
                    format!("{} {}", p.m.name, p.m.version),
                    format!("Custom playbook from {}. {}", p.dir.display(), p.m.description),
                ),
                None => t("Playbook", "The built-in playbook could not be loaded.".into()),
            },
            Row::Checks => {
                if !self.checked || self.checks.is_empty() {
                    t("Requirements", "Checking this PC...".into())
                } else {
                    let s: Vec<String> = self.checks.iter().map(|c| format!("{} {}", if c.ok { "OK:" } else { "Fix:" }, c.message)).collect();
                    t("Requirements", s.join("  |  "))
                }
            }
            Row::Opt(p, k) => match self.pb.as_ref().and_then(|b| b.m.options.get(p)).and_then(|pg| pg.items.get(k)) {
                Some(item) => (item.text.clone(), item.description.clone()),
                None => (String::new(), String::new()),
            },
            Row::Install => {
                let ok = !self.checks.is_empty() && apex_wizard::all_ok(&self.checks);
                let skipped = if self.desktop == Some(false) { self.desktop_only_selected() } else { 0 };
                let laptop = if skipped > 0 {
                    format!(" This PC looks like a laptop, so {skipped} steps that can freeze or break laptops are always skipped.")
                } else {
                    String::new()
                };
                t(
                    "Install",
                    format!(
                        "Runs {} steps for the options you picked. Save your work first: Windows restarts by itself when it finishes. Don't turn the PC off or use it while it runs.{laptop}{}",
                        self.steps_selected() - skipped,
                        if ok { "" } else { " Fix the requirements above first." }
                    ),
                )
            }
            Row::IsoSource => t(
                "Source ISO",
                if self.iso.source_iso.is_empty() { "Choose a stock Windows 10 or 11 ISO (from Microsoft).".into() } else { self.iso.source_iso.clone() },
            ),
            Row::IsoEdition => t(
                "Edition",
                match self.editions.get(self.edition_pos) {
                    Some(e) => format!("{} ({} of {}). Keeping one edition skips the edition screen in setup.", e.name, self.edition_pos + 1, self.editions.len()),
                    None => "Choose an ISO to list its editions.".into(),
                },
            ),
            Row::IsoSetup => t(
                "Windows setup",
                format!(
                    "Local account (you type your own user name and password during setup, no Microsoft login): {}. Skip the TPM, Secure Boot, RAM and CPU checks: {}.",
                    onoff(self.iso.local_account.is_some()),
                    onoff(self.iso.bypass_hw_checks)
                ),
            ),
            Row::IsoContents => t(
                "Contents",
                format!(
                    "Remove bloat apps from the image: {}. Install Splure OS at first sign-in (adds Apex and the playbook with the options above): {}.",
                    onoff(self.bloat),
                    onoff(self.include_os),
                ),
            ),
            Row::IsoBuild => t(
                "Build ISO",
                "Needs administrator rights, the Windows ADK (Deployment Tools) and about 25 GB free. Takes 5 to 30 minutes. Never writes to a USB drive.".into(),
            ),
            Row::UpdateMode => t(
                "Update mode",
                format!(
                    "Now: {}. Normal is stock behavior. Security only delays feature updates a year and quality updates 4 days. Paused turns automatic updates off (Pro editions only).",
                    ["Normal", "Security only", "Paused"][self.update_mode.min(2)]
                ),
            ),
        }
    }

    pub fn buttons(&self, i: usize) -> Vec<Button> {
        let idle = !self.busy();
        let rows = self.rows();
        let Some(&row) = rows.get(i) else { return vec![] };
        match row {
            Row::Intro => vec![btn("Open another playbook", false, idle)],
            Row::Checks => vec![btn("Re-check", false, idle)],
            Row::Opt(p, k) => {
                let Some(pg) = self.pb.as_ref().and_then(|b| b.m.options.get(p)) else { return vec![] };
                let id = &pg.items[k].id;
                let on = self.selected.contains(id);
                match pg.kind {
                    OptionKind::Checkbox => vec![btn(if on { "On" } else { "Off" }, on, idle)],
                    OptionKind::Radio => vec![btn(if on { "Selected" } else { "Select" }, on, idle && !on)],
                }
            }
            Row::Install => vec![btn("Install Splure OS", true, idle && !self.checks.is_empty() && apex_wizard::all_ok(&self.checks))],
            Row::IsoSource => vec![btn("Choose ISO", true, idle)],
            Row::IsoEdition => vec![btn("Previous", false, idle && self.editions.len() > 1), btn("Next", false, idle && self.editions.len() > 1)],
            Row::IsoSetup => vec![
                btn(format!("Local account: {}", onoff(self.iso.local_account.is_some())), false, idle),
                btn(format!("Skip checks: {}", onoff(self.iso.bypass_hw_checks)), false, idle),
            ],
            Row::IsoContents => vec![
                btn(format!("Remove apps: {}", onoff(self.bloat)), false, idle),
                btn(format!("Splure OS: {}", onoff(self.include_os)), false, idle),
            ],
            Row::IsoBuild => vec![btn("Build ISO", true, idle && !self.editions.is_empty())],
            Row::UpdateMode => (0..3).map(|k| btn(["Normal", "Security only", "Paused"][k], k == self.update_mode, idle)).collect(),
        }
    }

    pub fn click(&mut self, i: usize, label: &str) {
        let rows = self.rows();
        let Some(&row) = rows.get(i) else { return };
        match row {
            Row::Intro => {
                if let Some(dir) = pick_folder("Open a playbook folder (it holds playbook.json)") {
                    self.open_playbook(&dir);
                }
            }
            Row::Checks => self.recheck(),
            Row::Opt(p, k) => {
                let id = self.pb.as_ref().and_then(|b| b.m.options.get(p)).map(|pg| pg.items[k].id.clone());
                if let (Some(id), Some(b)) = (id, &self.pb) {
                    apex_wizard::toggle(&b.m, &mut self.selected, &id);
                }
            }
            Row::Install => self.install(),
            Row::IsoSource => {
                if let Some(p) = pick_file("Choose a Windows ISO", "ISO image", &["iso"]) {
                    self.iso.source_iso = p.clone();
                    self.editions.clear();
                    self.spawn(move |shared, ctx| {
                        let mut log = |s: String| push(shared, ctx, s);
                        let r = apex_iso::list_editions(&p, &mut log);
                        if let Ok(mut s) = shared.lock() {
                            s.editions = Some(r);
                        }
                    });
                }
            }
            Row::IsoEdition => {
                let n = self.editions.len().max(1);
                self.edition_pos = if label == "Previous" { (self.edition_pos + n - 1) % n } else { (self.edition_pos + 1) % n };
            }
            Row::IsoSetup => {
                if label.starts_with("Local") {
                    self.iso.local_account = if self.iso.local_account.is_some() { None } else { Some("User".into()) };
                } else {
                    self.iso.bypass_hw_checks = !self.iso.bypass_hw_checks;
                }
            }
            Row::IsoContents => {
                if label.starts_with("Remove") {
                    self.bloat = !self.bloat;
                } else {
                    self.include_os = !self.include_os;
                }
            }
            Row::IsoBuild => self.build(),
            Row::UpdateMode => self.set_update_mode(["Normal", "Security only", "Paused"].iter().position(|m| *m == label).unwrap_or(0)),
        }
    }

    // ---- actions ----------------------------------------------------------

    fn open_playbook(&mut self, dir: &str) {
        let path = Path::new(dir);
        let text = match std::fs::read_to_string(path.join("playbook.json")) {
            Ok(t) => t,
            Err(e) => return self.say(format!("No playbook.json in that folder: {e}")),
        };
        match load_manifest(&text) {
            Ok(m) => {
                self.say(format!("Opened {} {} ({} stages).", m.name, m.version, m.stages.len()));
                let exe_dir = if path.join("Executables").is_dir() { path.join("Executables") } else { path.to_path_buf() };
                self.selected = apex_wizard::default_selection(&m);
                self.pb = Some(Loaded { dir: path.to_path_buf(), exe_dir, builtin: false, m });
                self.checks.clear();
                self.checked = true;
                self.recheck();
            }
            Err(e) => self.say(format!("playbook.json is not valid: {e}")),
        }
    }

    fn recheck(&mut self) {
        self.spawn(|shared, ctx| {
            let f = host_facts();
            let desktop = crate::playbook_run::is_desktop();
            if let Ok(mut s) = shared.lock() {
                s.facts = Some(f);
                s.desktop = Some(desktop);
            }
            ctx.request_repaint();
        });
    }

    /// Where the playbook's files are on disk (extracting the built-in one first).
    fn prepare_dirs(p: &Loaded) -> Result<(PathBuf, PathBuf), String> {
        if p.builtin {
            crate::bundled_playbook::extract().ok_or_else(|| "Couldn't write the playbook files to ProgramData".to_string())
        } else {
            Ok((p.dir.clone(), p.exe_dir.clone()))
        }
    }

    fn install(&mut self) {
        let Some(p) = &self.pb else { return };
        let m = p.m.clone();
        let selected = self.selected.clone();
        let (dirs, builtin) = (Self::prepare_dirs(p), p.builtin);
        let _ = builtin;
        self.spawn(move |shared, ctx| {
            let log = |s: String| push(shared, ctx, s);
            let (playbook_dir, exe_dir) = match dirs {
                Ok(d) => d,
                Err(e) => return log(format!("Install stopped: {e}")),
            };
            let Ok(self_exe) = std::env::current_exe() else { return log("Install stopped: can't find this program".into()) };
            let env = RunEnv { exe_dir, playbook_dir, self_exe };
            env.apply();
            log(format!("Installing {} {} ({} steps)...", m.name, m.version, apex_wizard::step_count(&m, &selected)));
            let r = apex_wizard::run(
                &m,
                &selected,
                |steps| run_stage(steps, &env, &mut |s| push(shared, ctx, s)),
                |stage| log(format!("Stage: {stage}")),
            );
            match r {
                // Until the restart the taskbar and Start run with parts missing.
                Ok(()) if crate::playbook_run::restart_soon() => log("Install finished. Windows restarts in 60 seconds, so save your work now.".into()),
                Ok(()) => log("Install finished. Restart Windows now, before you use the PC.".into()),
                Err(e) => log(format!("Install stopped: {e}")),
            }
        });
    }

    /// Stages Apex, the playbook and a launcher script for the ISO's first boot.
    fn stage_payload(&self, p: &Loaded) -> Result<PathBuf, String> {
        let (playbook_dir, _) = Self::prepare_dirs(p)?;
        let stage = std::env::temp_dir().join("apex-iso-payload");
        let _ = std::fs::remove_dir_all(&stage);
        copy_dir(&playbook_dir, &stage.join("Playbook")).map_err(|e| e.to_string())?;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        std::fs::copy(&me, stage.join("SplureOSApex.exe")).map_err(|e| e.to_string())?;
        let mut ids: Vec<&String> = self.selected.iter().collect();
        ids.sort();
        let list = ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",");
        // Windows starts install.cmd from Explorer's first-logon hook, and everything it starts
        // dies when the playbook restarts Explorer. So it only registers a scheduled task (run
        // as this user, elevated) and starts it; Task Scheduler runs run.cmd on its own.
        // Tasks don't start on battery by default, so that is allowed for both of them.
        std::fs::write(
            stage.join("install.cmd"),
            "@echo off\r\nmkdir \"%ProgramData%\\SplureOSApex\" 2>nul\r\necho %date% %time% sign-in step started > \"%ProgramData%\\SplureOSApex\\firstlogon.txt\"\r\nschtasks /Create /TN \"Splure OS Apex Setup\" /TR \"\\\"%~dp0run.cmd\\\"\" /SC ONCE /ST 00:00 /RU \"%USERDOMAIN%\\%USERNAME%\" /RL HIGHEST /IT /F >> \"%ProgramData%\\SplureOSApex\\firstlogon.txt\" 2>&1\r\npowershell -NoProfile -ExecutionPolicy Bypass -Command \"Set-ScheduledTask -TaskName 'Splure OS Apex Setup' -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries)\" >nul 2>&1\r\nschtasks /Run /TN \"Splure OS Apex Setup\" >> \"%ProgramData%\\SplureOSApex\\firstlogon.txt\" 2>&1\r\n",
        )
        .map_err(|e| e.to_string())?;
        // run.cmd also registers a sign-in task, so a crash or restart mid-install resumes
        // (Apex remembers finished stages); it removes both tasks once the install is done.
        std::fs::write(
            stage.join("run.cmd"),
            format!(
                "@echo off\r\nschtasks /Create /TN \"Splure OS Apex Resume\" /TR \"\\\"%~dp0run.cmd\\\"\" /SC ONLOGON /RU \"%USERDOMAIN%\\%USERNAME%\" /RL HIGHEST /IT /F >nul 2>&1\r\npowershell -NoProfile -ExecutionPolicy Bypass -Command \"Set-ScheduledTask -TaskName 'Splure OS Apex Resume' -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries)\" >nul 2>&1\r\n\"%~dp0SplureOSApex.exe\" --install-playbook \"%~dp0Playbook\" \"{list}\" >> \"%ProgramData%\\SplureOSApex\\firstlogon.txt\" 2>&1\r\nif errorlevel 1 exit /b 1\r\nschtasks /Delete /TN \"Splure OS Apex Resume\" /F >nul 2>&1\r\nschtasks /Delete /TN \"Splure OS Apex Setup\" /F >nul 2>&1\r\n"
            ),
        )
        .map_err(|e| e.to_string())?;
        Ok(stage)
    }

    fn build(&mut self) {
        let Some(out) = save_iso() else { return };
        let Some(ed) = self.editions.get(self.edition_pos) else { return };
        let mut job = self.iso.clone();
        job.output_iso = out;
        job.edition_index = ed.index;
        job.remove_appx = if self.bloat { apex_iso::BLOAT_APPX.iter().map(|s| s.to_string()).collect() } else { vec![] };
        job.payload_dir = None;
        job.offline_registry = vec![];
        if self.include_os {
            match self.pb.as_ref().map(|p| self.stage_payload(p)) {
                Some(Ok(d)) => {
                    job.payload_dir = Some(d.display().to_string());
                    if self.selected.contains("tweak-powershell") {
                        job.remove_appx.extend(apex_iso::STUBBORN_APPX.map(String::from));
                    }
                }
                Some(Err(e)) => return self.say(format!("Couldn't prepare Splure OS for the ISO: {e}")),
                None => {}
            }
        }
        for l in apex_iso::plan_lines(&job) {
            self.say(format!("Plan: {l}"));
        }
        self.spawn(move |shared, ctx| {
            let mut log = |s: String| push(shared, ctx, s);
            if let Err(e) = apex_iso::build(&job, &mut log) {
                log(format!("ISO build failed: {e}"));
                if e == apex_iso::ADK_MISSING {
                    let _ = crate::ui::open_url(apex_iso::ADK_URL);
                }
            }
        });
    }

    fn set_update_mode(&mut self, mode: usize) {
        match run_steps(&update_steps(mode), &mut |_| {}) {
            Ok(()) => {
                self.update_mode = mode;
                self.say(format!("Windows Update mode: {}. Restart Windows Update or the PC to apply.", ["Normal", "Security only", "Paused"][mode]));
            }
            Err(e) => self.say(format!("Couldn't change the update mode: {e}")),
        }
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

fn push(shared: &Arc<Mutex<Shared>>, ctx: &Context, s: String) {
    if let Ok(mut g) = shared.lock() {
        g.log.push(s);
    }
    ctx.request_repaint();
}

/// Stages whose plain registry values are safe to write into the image at build time.
const OFFLINE_LOOKS: [&str; 3] = ["Dark Theme", "Centered Taskbar Icons", "Hide Desktop Icons"];
const OFFLINE_ALL: [&str; 2] = ["Registry Tweaks", "Power Tweaks"];

/// Moves the machine-wide and Default-user registry values of the selected stages out of the
/// staged playbook and returns them, so they can be written into the image instead of being
/// applied on first boot. Services, commands and everything else stay in the playbook.
///
/// Not used right now: the Preload option was taken out of the Toolkit page until it is proven
/// not to break Windows first-run setup.
#[allow(dead_code)]
fn split_offline_registry(file: &Path, selected: &std::collections::HashSet<String>, everything: bool) -> Result<Vec<apex_iso::RegOp>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let mut doc: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut ops = vec![];
    for stage in doc["stages"].as_array_mut().into_iter().flatten() {
        let name = stage["name"].as_str().unwrap_or("").to_string();
        let active = stage["option"].as_str().map_or(true, |o| selected.contains(o));
        if !active || !(OFFLINE_LOOKS.contains(&name.as_str()) || (everything && OFFLINE_ALL.contains(&name.as_str()))) {
            continue;
        }
        let Some(steps) = stage["steps"].as_array_mut() else { continue };
        steps.retain(|st| {
            // The image can end up on a laptop, so desktop-only values wait for the first sign-in.
            if st["type"] != "registry" || st["desktopOnly"] == true {
                return true;
            }
            let op = apex_iso::RegOp {
                path: st["path"].as_str().unwrap_or("").to_string(),
                name: st["name"].as_str().unwrap_or("").to_string(),
                kind: st["kind"].as_str().unwrap_or("").to_string(),
                value: match &st["value"] {
                    serde_json::Value::String(v) => v.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => return true,
                },
            };
            if apex_iso::reg_add_args(&op).is_some() {
                ops.push(op);
                false
            } else {
                true
            }
        });
    }
    std::fs::write(file, serde_json::to_string(&doc).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preloading_moves_registry_values_out_of_the_playbook() {
        let dir = std::env::temp_dir().join("apex-split-test");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("playbook.json");
        std::fs::write(&file, crate::bundled_playbook::PLAYBOOK_JSON).unwrap();
        let m = apex_wizard::parse::<Step>(crate::bundled_playbook::PLAYBOOK_JSON).unwrap();
        let selected = apex_wizard::default_selection(&m);
        let before = apex_wizard::step_count(&m, &selected);
        let ops = split_offline_registry(&file, &selected, true).unwrap();
        assert!(ops.len() > 500, "{}", ops.len());
        let after = apex_wizard::parse::<Step>(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(apex_wizard::step_count(&after, &selected) + ops.len(), before);
        assert!(!ops.iter().any(|o| o.name == "Win32PrioritySeparation"), "the image must not hold desktop-only values");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_modes_always_clear_first() {
        assert!(update_steps(0).iter().all(|s| s.kind == "registrydelete"));
        assert!(update_steps(1).iter().any(|s| s.name.as_deref() == Some("DeferFeatureUpdates") && s.kind == "registry"));
        assert!(update_steps(2).iter().any(|s| s.name.as_deref() == Some("NoAutoUpdate") && s.kind == "registry"));
    }

    #[test]
    fn built_in_playbook_loads_and_rows_work() {
        let m = load_manifest(crate::bundled_playbook::PLAYBOOK_JSON).expect("playbook.json parses");
        assert!(m.stages.len() > 10 && m.options.len() == 5);
        let tk = Toolkit::new(&Context::default());
        let n = tk.row_count();
        assert!(n > 15);
        for r in 0..n {
            assert!(!tk.text(r).0.is_empty(), "row {r} has a title");
            assert!(!tk.buttons(r).is_empty(), "row {r} has a button");
        }
        assert_eq!(tk.group_before(0).as_deref(), Some("Install Splure OS"));
        let install = (0..n).find(|&r| tk.text(r).0 == "Install").unwrap();
        assert!(!tk.text(install).1.contains("laptop"));
        let tk = Toolkit { desktop: Some(false), ..tk };
        assert!(tk.text(install).1.contains(&format!("{} steps that can freeze or break laptops", tk.desktop_only_selected())));
        assert!(tk.desktop_only_selected() > 80);
        // Default options select real stages.
        assert!(tk.steps_selected() > 1000);
    }
}
