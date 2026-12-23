use std::collections::HashSet;

use super::process::{self, last_line};
use crate::data::AppEntry;

const OK_CODES: [i32; 3] = [0, 0x8A15_002Bu32 as i32, 0x8A15_0061u32 as i32];

#[cfg(windows)]
pub fn save_setup(json: &str) -> Result<Option<String>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Export setup")
        .add_filter("Splure setup", &["splure"])
        .set_file_name("my-setup.splure")
        .save_file()
    else {
        return Ok(None);
    };
    std::fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

#[cfg(windows)]
pub fn load_setup() -> Result<Option<String>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Import setup")
        .add_filter("Splure setup", &["splure", "json"])
        .pick_file()
    else {
        return Ok(None);
    };
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn save_setup(_: &str) -> Result<Option<String>, String> {
    Err("Only available on Windows.".into())
}

#[cfg(not(windows))]
pub fn load_setup() -> Result<Option<String>, String> {
    Err("Only available on Windows.".into())
}

pub fn tamper_on() -> bool {
    matches!(
        super::registry::get(
            "HKLM\\SOFTWARE\\Microsoft\\Windows Defender\\Features",
            "TamperProtection",
        ),
        Some(super::registry::RegData::Dword(d)) if d & 1 == 1
    )
}

pub fn open_tamper_settings() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .arg("windowsdefender://threatsettings")
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

pub fn online() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    ["cdn.winget.microsoft.com:443", "www.msftconnecttest.com:80"]
        .iter()
        .any(|host| {
            host.to_socket_addrs().is_ok_and(|mut addrs| {
                addrs.any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
            })
        })
}

pub fn winget_available() -> bool {
    winget_version().is_some()
}

/// Major and minor version of the installed winget.
fn winget_version() -> Option<(u32, u32)> {
    process::run("winget", &["--version"]).ok().filter(|r| r.code == 0).map(|r| parse_version(&r.output))
}

fn parse_version(text: &str) -> (u32, u32) {
    let mut parts = last_line(text).trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

/// Options that winget before 1.4 doesn't know; it refuses the whole command over them.
const NEW_OPTIONS: [&str; 2] = ["--disable-interactivity", "--include-unknown"];
const INVALID_ARGUMENTS: i32 = 0x8A15_0002u32 as i32;

fn run_winget(args: &[&str]) -> Result<process::RunResult, String> {
    let r = process::run("winget", args)?;
    if r.code != INVALID_ARGUMENTS {
        return Ok(r);
    }
    process::run("winget", &without_new_options(args))
}

fn without_new_options<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter().copied().filter(|a| !NEW_OPTIONS.contains(a)).collect()
}

/// Older Windows images ship winget 1.2, which also looks for its app list at an address
/// Microsoft has moved away from. The Store would update it, but Splure OS can turn that off.
pub fn winget_outdated() -> bool {
    winget_version().is_some_and(|v| v < (1, 4))
}

/// Installs the current winget from Microsoft's GitHub releases. Windows checks the
/// package's signature before installing it.
pub fn update_winget() -> Result<(), String> {
    let r = process::powershell(UPDATE_WINGET)?;
    if r.code != 0 {
        return Err(last_line(&r.output).to_string());
    }
    // The winget command can take a moment to point at the new version.
    for _ in 0..15 {
        if winget_version().is_some_and(|v| v >= (1, 4)) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err("the new version didn't become active".into())
}

const UPDATE_WINGET: &str = r#"[Net.ServicePointManager]::SecurityProtocol = 'Tls12'
$dir = Join-Path $env:TEMP "apex-winget-$PID"
$url = 'https://github.com/microsoft/winget-cli/releases/latest/download'
$bundle = 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle'
New-Item $dir -ItemType Directory -Force | Out-Null
try {
  foreach ($file in $bundle, 'DesktopAppInstaller_Dependencies.zip') {
    Invoke-WebRequest "$url/$file" -OutFile "$dir\$file" -UseBasicParsing
  }
  Expand-Archive "$dir\DesktopAppInstaller_Dependencies.zip" "$dir\deps" -Force
  $deps = (Get-ChildItem "$dir\deps\x64" -Filter *.appx).FullName
  Add-AppxPackage -Path "$dir\$bundle" -DependencyPath $deps -ForceApplicationShutdown
} catch {
  Write-Output $_.Exception.Message.Split("`n")[0].Trim()
  exit 1
} finally {
  Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
}"#;

pub fn installed_ids() -> Result<HashSet<String>, String> {
    let tmp = std::env::temp_dir().join(format!(
        "splure-winget-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    let path = tmp.to_string_lossy().to_string();
    let _ = run_winget(
        &[
            "export",
            "-o",
            &path,
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    );
    let text = std::fs::read_to_string(&tmp);
    let _ = std::fs::remove_file(&tmp);
    let text = text.map_err(|e| format!("winget export failed: {e}"))?;
    let doc: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut ids = HashSet::new();
    for src in doc["Sources"].as_array().into_iter().flatten() {
        for pkg in src["Packages"].as_array().into_iter().flatten() {
            if let Some(id) = pkg["PackageIdentifier"].as_str() {
                ids.insert(id.to_ascii_lowercase());
            }
        }
    }
    Ok(ids)
}

#[derive(Clone, Copy, PartialEq)]
pub enum AppMode {
    Install,
    Uninstall,
    Upgrade,
}

impl AppMode {
    pub fn verb(self) -> &'static str {
        match self {
            AppMode::Install => "install",
            AppMode::Uninstall => "uninstall",
            AppMode::Upgrade => "upgrade",
        }
    }
}

pub fn upgradable(ids: &[String]) -> HashSet<String> {
    let out = run_winget(
        &[
            "upgrade",
            "--include-unknown",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    )
    .map(|r| r.output.to_ascii_lowercase())
    .unwrap_or_default();
    ids.iter()
        .filter(|id| {
            let id = id.to_ascii_lowercase();
            out.split_whitespace().any(|w| w == id)
        })
        .map(|id| id.to_ascii_lowercase())
        .collect()
}

pub fn windows_version() -> String {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name: &str| match super::registry::get(key, name) {
        Some(super::registry::RegData::Text(s)) => s,
        _ => String::new(),
    };
    let build: u32 = text("CurrentBuild").parse().unwrap_or(0);
    let name = if build >= 22000 {
        "Windows 11"
    } else if build > 0 {
        "Windows 10"
    } else {
        "Windows"
    };
    let display = text("DisplayVersion");
    if display.is_empty() {
        name.to_string()
    } else {
        format!("{name} {display}")
    }
}

pub fn restart_pc() -> Result<(), String> {
    let r = process::run("shutdown", &["/r", "/t", "5"])?;
    if r.code == 0 {
        Ok(())
    } else {
        Err(r.output)
    }
}

pub fn winget(mode: AppMode, app: &AppEntry) -> Result<(), String> {
    let id = app.id.as_str();
    let install = mode != AppMode::Uninstall;
    let mut args = vec![mode.verb(), "--id", id, "-e", "--silent"];
    if install {
        // Without a source, a problem with the Store's own list fails the install too.
        args.extend(["--source", "winget", "--accept-package-agreements"]);
    }
    args.extend(["--accept-source-agreements", "--disable-interactivity"]);
    let r = run_winget(&args)?;
    if let (true, NO_ADMIN, Some(silent)) = (install, r.code, &app.silent_args) {
        return install_without_admin(id, silent);
    }
    if OK_CODES.contains(&r.code) {
        Ok(())
    } else {
        Err(format!("0x{:08X}: {}", r.code as u32, last_line(&r.output)))
    }
}

/// winget's "this installer can't be run from an administrator context".
const NO_ADMIN: i32 = 0x8A15_0056u32 as i32;

/// Downloads the installer with winget, which checks its hash, and runs it without
/// administrator rights. Splure OS turns UAC off, so a normal launch would still be admin.
fn install_without_admin(id: &str, silent: &str) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("apex-installer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.to_string_lossy();
    let args = ["download", "--id", id, "-e", "--source", "winget", "-d", &path, "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"];
    let result = run_winget(&args).and_then(|r| {
        if r.code != 0 {
            return Err(format!("0x{:08X}: {}", r.code as u32, last_line(&r.output)));
        }
        let exe = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
            .ok_or("no installer: winget downloaded nothing to run")?;
        match process::run_without_admin(&exe, silent, std::time::Duration::from_secs(600))? {
            0 => Ok(()),
            code => Err(format!("installer code {code}: it ran without admin rights but failed")),
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    result
}

pub fn create_restore_point() -> Result<(), String> {
    let script = "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore' -Name SystemRestorePointCreationFrequency -Value 0 -Type DWord; \
Enable-ComputerRestore -Drive \"$env:SystemDrive\\\"; \
Checkpoint-Computer -Description 'Splure OS Apex' -RestorePointType MODIFY_SETTINGS";
    let r = process::powershell(script)?;
    if r.code == 0 {
        Ok(())
    } else {
        Err(r.output)
    }
}

pub struct Release {
    pub tag: String,
    pub url: String,
    pub asset: Option<String>,
}

fn version(s: &str) -> Vec<u32> {
    let mut v: Vec<u32> = s
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| p.trim().parse().unwrap_or(0))
        .collect();
    v.resize(3, 0);
    v
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    version(remote) > version(current)
}

pub fn latest_release(repo: &str) -> Result<Release, String> {
    let script = format!(
        "try {{ \
$r = Invoke-RestMethod -Uri 'https://api.github.com/repos/{repo}/releases/latest' -Headers @{{ 'User-Agent' = 'SplureOSApex'; 'Accept' = 'application/vnd.github+json' }} -TimeoutSec 15; \
$a = $r.assets | Where-Object {{ $_.name -eq 'SplureOSApex.exe' }} | Select-Object -First 1; \
[pscustomobject]@{{ tag = $r.tag_name; url = $r.html_url; asset = $a.browser_download_url }} | ConvertTo-Json -Compress \
}} catch {{ \
$code = 0; if ($_.Exception.Response) {{ $code = [int]$_.Exception.Response.StatusCode }}; \
[pscustomobject]@{{ error = $code }} | ConvertTo-Json -Compress \
}}"
    );
    let r = process::powershell(&script)?;
    let v: serde_json::Value = serde_json::from_str(last_line(&r.output))
        .map_err(|_| "Couldn't reach GitHub.".to_string())?;
    if let Some(code) = v.get("error").and_then(|c| c.as_i64()) {
        return Err(match code {
            404 => "No releases published yet.".to_string(),
            403 | 429 => "GitHub rate limit reached. Try again later.".to_string(),
            0 => "Couldn't reach GitHub. Check your connection.".to_string(),
            c => format!("GitHub returned an error ({c})."),
        });
    }
    let tag = v["tag"].as_str().unwrap_or("").to_string();
    if tag.is_empty() {
        return Err("No releases published yet.".into());
    }
    Ok(Release {
        url: v["url"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("https://github.com/{repo}/releases")),
        asset: v["asset"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        tag,
    })
}

pub fn self_update(asset: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("Can't find the app folder.")?;
    let new = dir.join("SplureOSApex.new.exe");
    let old = dir.join("SplureOSApex.old.exe");
    let q = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$ProgressPreference = 'SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; \
Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing -TimeoutSec 180",
        q(asset),
        q(&new.display().to_string())
    );
    let r = process::powershell(&script)?;
    let bytes = std::fs::read(&new).map_err(|_| {
        if r.code != 0 {
            "Download failed. Check your connection.".to_string()
        } else {
            "Download failed.".to_string()
        }
    })?;
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        let _ = std::fs::remove_file(&new);
        return Err("The download wasn't a valid app file.".into());
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace the app: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Couldn't replace the app: {e}"));
    }
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Updated, but couldn't restart: {e}"))?;
    Ok(())
}

pub fn cleanup_update() {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    {
        let _ = std::fs::remove_file(dir.join("SplureOSApex.old.exe"));
        let _ = std::fs::remove_file(dir.join("SplureOSApex.new.exe"));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_winget_is_recognised_and_gets_only_options_it_knows() {
        assert_eq!(super::parse_version("v1.2.10691"), (1, 2));
        assert!(super::parse_version("v1.2.10691") < (1, 4));
        assert!(super::parse_version("v1.30.320") > (1, 4));
        assert!(super::parse_version("v1.12.10-preview") > (1, 4));
        assert_eq!(super::without_new_options(&["install", "--id", "X", "--disable-interactivity"]), ["install", "--id", "X"]);
    }

    #[test]
    fn compares_versions() {
        assert!(super::is_newer("v1.0.2", "1.0.1"));
        assert!(super::is_newer("2.0", "1.9.9"));
        assert!(!super::is_newer("v1.0.1", "1.0.1"));
        assert!(!super::is_newer("1.0", "1.0.1"));
    }
}
