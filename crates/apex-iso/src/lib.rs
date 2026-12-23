//! ISO builder for Splure OS Apex.
//!
//! Pure helpers (planning, unattend.xml, DISM output parsing) are unit tested on
//! any OS. `build` and `list_editions` shell out to PowerShell, robocopy, DISM
//! and oscdimg, so they only work on Windows.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IsoJob {
    pub source_iso: String,
    pub work_dir: String,
    pub output_iso: String,
    /// WIM image index of the edition to keep.
    pub edition_index: u32,
    pub local_account: Option<String>,
    pub bypass_hw_checks: bool,
    pub computer_name: Option<String>,
    /// Provisioned app name prefixes to remove, e.g. "Microsoft.BingNews".
    pub remove_appx: Vec<String>,
    /// Folder copied into the image at C:\Splure\Payload. If it holds install.cmd,
    /// Windows runs it once at the end of setup.
    pub payload_dir: Option<String>,
    /// Registry values written straight into the image, so first boot has less to do.
    #[serde(default)]
    pub offline_registry: Vec<RegOp>,
}

/// One registry value, in the playbook's own path style (HKLM, HKCU or HKCR).
/// HKCU values go into the Default user profile, so new accounts inherit them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegOp {
    pub path: String,
    pub name: String,
    /// DWord, String or ExpandString.
    pub kind: String,
    pub value: String,
}

const H_SOFT: &str = "APEXSOFT";
const H_SYS: &str = "APEXSYS";
const H_USER: &str = "APEXUSER";

/// Where a live registry path lives once the image's hives are loaded under HKLM\APEX*.
/// Returns None for hives that are never edited offline.
pub fn offline_target(path: &str) -> Option<String> {
    let (root, rest) = path.split_once('\\')?;
    let rest_l = rest.to_ascii_lowercase();
    match root.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => {
            if let Some(r) = strip_prefix_ci(rest, "SOFTWARE\\") {
                Some(format!("HKLM\\{H_SOFT}\\{r}"))
            } else if rest_l == "software" {
                Some(format!("HKLM\\{H_SOFT}"))
            } else if let Some(r) = strip_prefix_ci(rest, "SYSTEM\\CurrentControlSet\\") {
                Some(format!("HKLM\\{H_SYS}\\ControlSet001\\{r}"))
            } else {
                strip_prefix_ci(rest, "SYSTEM\\").map(|r| format!("HKLM\\{H_SYS}\\{r}"))
            }
        }
        "HKCU" | "HKEY_CURRENT_USER" => Some(format!("HKLM\\{H_USER}\\{rest}")),
        "HKCR" | "HKEY_CLASSES_ROOT" => Some(format!("HKLM\\{H_SOFT}\\Classes\\{rest}")),
        _ => None,
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s.is_char_boundary(prefix.len()) && s[..prefix.len()].eq_ignore_ascii_case(prefix)).then(|| &s[prefix.len()..])
}

/// `reg add` arguments for one value, or None if it can't be written offline.
pub fn reg_add_args(op: &RegOp) -> Option<Vec<String>> {
    let target = offline_target(&op.path)?;
    let ty = match op.kind.to_ascii_lowercase().as_str() {
        "dword" => "REG_DWORD",
        "string" => "REG_SZ",
        "expandstring" => "REG_EXPAND_SZ",
        _ => return None,
    };
    let mut a = vec!["add".to_string(), target];
    if op.name.is_empty() {
        a.push("/ve".into());
    } else {
        a.extend(["/v".to_string(), op.name.clone()]);
    }
    a.extend(["/t".to_string(), ty.to_string(), "/d".to_string(), op.value.clone(), "/f".to_string()]);
    Some(a)
}

/// Loads the mounted image's hives, writes the values, and unloads them again.
fn apply_offline_registry(mount: &Path, ops: &[RegOp], log: &mut dyn FnMut(String)) -> Result<(), String> {
    let cfg = mount.join(r"Windows\System32\config");
    let hives = [
        (H_SOFT, cfg.join("SOFTWARE")),
        (H_SYS, cfg.join("SYSTEM")),
        (H_USER, mount.join(r"Users\Default\NTUSER.DAT")),
    ];
    let mut loaded: Vec<&str> = vec![];
    let mut result = Ok(());
    for (name, file) in &hives {
        match run("reg.exe", &["load".into(), format!("HKLM\\{name}"), file.display().to_string()], log) {
            Ok(_) => loaded.push(name),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    if result.is_ok() {
        let (mut ok, mut failed) = (0usize, 0usize);
        for op in ops {
            let Some(args) = reg_add_args(op) else { continue };
            let mut quiet = |_: String| {};
            match run("reg.exe", &args, &mut quiet) {
                Ok(_) => ok += 1,
                Err(_) => failed += 1,
            }
        }
        log(format!("  {ok} settings written into the image{}", if failed > 0 { format!(", {failed} skipped") } else { String::new() }));
    }
    // Handles can linger for a moment; unloading too early fails.
    for name in loaded.iter().rev() {
        let mut done = false;
        for _ in 0..6 {
            let mut quiet = |_: String| {};
            if run("reg.exe", &["unload".into(), format!("HKLM\\{name}")], &mut quiet).is_ok() {
                done = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        if !done && result.is_ok() {
            result = Err(format!("Couldn't unload the image's {name} registry hive"));
        }
    }
    result
}

/// Apps the playbook removes that were still there after a first sign-in install. Taking them
/// out of the image means Windows never installs them.
pub const STUBBORN_APPX: [&str; 3] = ["Microsoft.MicrosoftStickyNotes", "MicrosoftCorporationII.QuickAssist", "MicrosoftCorporationII.MicrosoftFamily"];

/// Provisioned apps removed by the "Remove bloat apps" option.
pub const BLOAT_APPX: [&str; 14] = [
    "Microsoft.BingNews",
    "Microsoft.BingWeather",
    "Microsoft.GetHelp",
    "Microsoft.Getstarted",
    "Microsoft.MicrosoftOfficeHub",
    "Microsoft.MicrosoftSolitaireCollection",
    "Microsoft.People",
    "Microsoft.WindowsFeedbackHub",
    "Microsoft.WindowsMaps",
    "Microsoft.YourPhone",
    "Microsoft.ZuneMusic",
    "Microsoft.ZuneVideo",
    "Clipchamp.Clipchamp",
    "Microsoft.549981C3F5F10",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Edition {
    pub index: u32,
    pub name: String,
}

/// Parses `dism /Get-WimInfo` output.
pub fn parse_wim_info(text: &str) -> Vec<Edition> {
    let mut out = Vec::new();
    let mut index = None;
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        match k.trim() {
            "Index" => index = v.trim().parse::<u32>().ok(),
            "Name" => {
                if let Some(i) = index.take() {
                    out.push(Edition { index: i, name: v.trim().to_string() });
                }
            }
            _ => {}
        }
    }
    out
}

/// Parses `dism /Get-ProvisionedAppxPackages` output into package names.
pub fn parse_provisioned(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim() == "PackageName")
        .map(|(_, v)| v.trim().to_string())
        .collect()
}

/// True when the full package name starts with one of the wanted prefixes
/// (followed by `_`, as in `Microsoft.BingNews_4.5.0.0_neutral_~_8wekyb3d8bbwe`).
pub fn appx_matches(package: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| package.strip_prefix(p.as_str()).is_some_and(|r| r.starts_with('_')))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const ASM: &str = r#"processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS""#;

/// Generates autounattend.xml for the job.
pub fn unattend_xml(job: &IsoJob) -> String {
    // Setup reads <UserData>/<ProductKey> whenever the windowsPE section exists, and
    // stops with "cannot read the <ProductKey> setting" if it is missing. An empty key
    // means "no key"; Windows installs unactivated and asks later.
    let user_data = "<UserData><AcceptEula>true</AcceptEula><ProductKey><Key></Key><WillShowUI>OnError</WillShowUI></ProductKey></UserData>";
    let mut items = String::new();
    if job.bypass_hw_checks {
        let cmds = ["BypassTPMCheck", "BypassSecureBootCheck", "BypassRAMCheck", "BypassCPUCheck"];
        for (n, c) in cmds.iter().enumerate() {
            items.push_str(&format!(
                "<RunSynchronousCommand wcm:action=\"add\"><Order>{}</Order><Path>reg add HKLM\\SYSTEM\\Setup\\LabConfig /v {c} /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>",
                n + 1
            ));
        }
        items = format!("<RunSynchronous>{items}</RunSynchronous>");
    }
    let pe = format!("<settings pass=\"windowsPE\"><component name=\"Microsoft-Windows-Setup\" {ASM}>{items}{user_data}</component></settings>");
    let mut spec = String::new();
    if job.payload_dir.is_some() {
        // The playbook turns automatic device encryption off, but only after sign-in. By then
        // Windows may have started it, and shows "BitLocker could not be enabled" popups.
        spec.push_str(&format!(
            "<component name=\"Microsoft-Windows-Deployment\" {ASM}><RunSynchronous><RunSynchronousCommand wcm:action=\"add\"><Order>1</Order><Path>reg add HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand></RunSynchronous></component>"
        ));
    }
    if let Some(n) = &job.computer_name {
        spec.push_str(&format!("<component name=\"Microsoft-Windows-Shell-Setup\" {ASM}><ComputerName>{}</ComputerName></component>", xml_escape(n)));
    }
    let specialize = if spec.is_empty() { spec } else { format!("<settings pass=\"specialize\">{spec}</settings>") };
    let mut oobe = String::from("<HideEULAPage>true</HideEULAPage><ProtectYourPC>3</ProtectYourPC>");
    // No account is created here: with online accounts hidden, Windows setup asks the
    // person for their own user name and password (empty passwords break first-run setup).
    if job.local_account.is_some() {
        oobe.push_str("<HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>");
    }
    // Splure OS runs at the first sign-in (as that user), not at the end of Windows setup:
    // the playbook restarts services and the PC, which breaks first-run setup.
    let accounts = if job.payload_dir.is_some() {
        "<FirstLogonCommands><SynchronousCommand wcm:action=\"add\"><Order>1</Order><CommandLine>cmd /c \"C:\\Splure\\Payload\\install.cmd\"</CommandLine><Description>Splure OS</Description></SynchronousCommand></FirstLogonCommands>"
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">{pe}{specialize}<settings pass=\"oobeSystem\"><component name=\"Microsoft-Windows-Shell-Setup\" {ASM}><OOBE>{oobe}</OOBE>{accounts}</component></settings></unattend>\n"
    )
}

/// Human-readable list of what a build will do, for the preview.
pub fn plan_lines(job: &IsoJob) -> Vec<String> {
    let mut v = vec![
        format!("Mount {}", job.source_iso),
        format!("Copy its files to {}\\iso", job.work_dir),
        format!("dism /Export-Image  (keep edition index {})", job.edition_index),
        "dism /Mount-Image".to_string(),
    ];
    if !job.remove_appx.is_empty() {
        v.push(format!("dism /Remove-ProvisionedAppxPackage for {} app families", job.remove_appx.len()));
    }
    if !job.offline_registry.is_empty() {
        v.push(format!("Write {} registry settings into the image", job.offline_registry.len()));
    }
    if let Some(p) = &job.payload_dir {
        v.push(format!("Copy {p} into the image at C:\\Splure\\Payload"));
    }
    v.push("dism /Unmount-Image /Commit".into());
    v.push("Write autounattend.xml".into());
    v.push(format!("oscdimg -> {}", job.output_iso));
    v
}

/// Arguments for oscdimg (BIOS + UEFI bootable ISO).
pub fn oscdimg_args(iso_dir: &str, output: &str) -> Vec<String> {
    vec![
        "-m".into(),
        "-o".into(),
        "-u2".into(),
        "-udfver102".into(),
        format!("-bootdata:2#p0,e,b{iso_dir}\\boot\\etfsboot.com#pEF,e,b{iso_dir}\\efi\\microsoft\\boot\\efisys.bin"),
        iso_dir.to_string(),
        output.to_string(),
    ]
}

fn run(prog: &str, args: &[String], log: &mut dyn FnMut(String)) -> Result<String, String> {
    let mut c = Command::new(prog);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().map_err(|e| format!("{prog}: {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let code = out.status.code().unwrap_or(-1);
    // robocopy uses 0..=7 for success.
    let ok = if prog.eq_ignore_ascii_case("robocopy") { code < 8 } else { code == 0 };
    if !ok {
        let tail: Vec<&str> = text.lines().rev().take(4).collect();
        log(format!("{prog} failed ({code}): {}", tail.into_iter().rev().collect::<Vec<_>>().join(" | ")));
        return Err(format!("{prog} exited with {code}"));
    }
    Ok(text)
}

fn ps(script: &str, log: &mut dyn FnMut(String)) -> Result<String, String> {
    run(
        "powershell.exe",
        &["-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), script.into()],
        log,
    )
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Mounts the ISO and returns its drive letter, e.g. "E".
fn mount_iso(iso: &str, log: &mut dyn FnMut(String)) -> Result<String, String> {
    let out = ps(
        &format!("(Mount-DiskImage -ImagePath {} -PassThru | Get-Volume).DriveLetter", ps_quote(iso)),
        log,
    )?;
    let letter = out.trim().chars().next().ok_or("The ISO mounted but has no drive letter")?;
    Ok(letter.to_string())
}

fn dismount_iso(iso: &str, log: &mut dyn FnMut(String)) {
    let _ = ps(&format!("Dismount-DiskImage -ImagePath {} | Out-Null", ps_quote(iso)), log);
}

fn wim_in(root: &Path) -> Option<PathBuf> {
    ["install.wim", "install.esd"].iter().map(|n| root.join("sources").join(n)).find(|p| p.exists())
}

/// Lists the editions in the ISO. Mounts and dismounts it.
pub fn list_editions(iso: &str, log: &mut dyn FnMut(String)) -> Result<Vec<Edition>, String> {
    let letter = mount_iso(iso, log)?;
    let root = PathBuf::from(format!("{letter}:\\"));
    let res = (|| {
        let wim = wim_in(&root).ok_or("No install.wim or install.esd in this ISO")?;
        let out = run("dism.exe", &["/English".into(), "/Get-WimInfo".into(), format!("/WimFile:{}", wim.display())], log)?;
        let e = parse_wim_info(&out);
        if e.is_empty() { Err("No editions found".to_string()) } else { Ok(e) }
    })();
    dismount_iso(iso, log);
    res
}

/// Error text when the Windows ADK (oscdimg) isn't installed.
pub const ADK_MISSING: &str = "The Windows ADK isn't installed. Opening its download page: install it with only the 'Deployment Tools' feature ticked, then build again.";
/// Where to download the Windows ADK.
pub const ADK_URL: &str = "https://learn.microsoft.com/windows-hardware/get-started/adk-install";

fn find_oscdimg() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles(x86)")?;
    let p = Path::new(&pf).join(r"Windows Kits\10\Assessment and Deployment Kit\Deployment Tools\amd64\Oscdimg\oscdimg.exe");
    p.exists().then_some(p)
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

/// Runs the whole build. Needs administrator rights and the Windows ADK
/// (oscdimg) installed. Mounted images are unmounted on failure.
pub fn build(job: &IsoJob, log: &mut dyn FnMut(String)) -> Result<(), String> {
    let work = PathBuf::from(&job.work_dir);
    let iso_dir = work.join("iso");
    let mount = work.join("mount");
    let oscdimg = find_oscdimg()
        .ok_or(ADK_MISSING)?;
    if work.exists() {
        let _ = run("dism.exe", &["/Cleanup-Mountpoints".into()], log);
        std::fs::remove_dir_all(&work).map_err(|e| format!("Can't clear the work folder: {e}"))?;
    }
    std::fs::create_dir_all(&mount).map_err(|e| e.to_string())?;

    log("Mounting the source ISO...".into());
    let letter = mount_iso(&job.source_iso, log)?;
    log("Copying ISO files (this takes a few minutes)...".into());
    let copy = run(
        "robocopy",
        &[format!("{letter}:\\"), iso_dir.display().to_string(), "/E".into(), "/NFL".into(), "/NDL".into(), "/NJH".into(), "/NJS".into(), "/NP".into()],
        log,
    );
    dismount_iso(&job.source_iso, log);
    copy?;
    let _ = run("attrib", &["-r".into(), format!("{}\\*", iso_dir.display()), "/s".into()], log);

    let src = wim_in(&iso_dir).ok_or("No install.wim or install.esd in this ISO")?;
    let one = work.join("install-one.wim");
    log(format!("Keeping edition index {}...", job.edition_index));
    run("dism.exe", &["/Export-Image".into(), format!("/SourceImageFile:{}", src.display()), format!("/SourceIndex:{}", job.edition_index), format!("/DestinationImageFile:{}", one.display()), "/Compress:max".into()], log)?;

    log("Mounting the image...".into());
    run("dism.exe", &["/Mount-Image".into(), format!("/ImageFile:{}", one.display()), "/Index:1".into(), format!("/MountDir:{}", mount.display())], log)?;
    let edit = (|| -> Result<(), String> {
        if !job.remove_appx.is_empty() {
            log("Removing apps...".into());
            let listing = run("dism.exe", &[format!("/Image:{}", mount.display()), "/English".into(), "/Get-ProvisionedAppxPackages".into()], log)?;
            for pkg in parse_provisioned(&listing).into_iter().filter(|p| appx_matches(p, &job.remove_appx)) {
                log(format!("  {pkg}"));
                run("dism.exe", &[format!("/Image:{}", mount.display()), "/Remove-ProvisionedAppxPackage".into(), format!("/PackageName:{pkg}")], log)?;
            }
        }
        if !job.offline_registry.is_empty() {
            log("Writing Splure OS settings into the image...".into());
            apply_offline_registry(&mount, &job.offline_registry, log)?;
        }
        if let Some(p) = &job.payload_dir {
            log("Adding the Splure OS payload...".into());
            copy_dir(Path::new(p), &mount.join(r"Splure\Payload")).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    let commit = if edit.is_ok() { "/Commit" } else { "/Discard" };
    log("Saving the image...".into());
    let unmount = run("dism.exe", &["/Unmount-Image".into(), format!("/MountDir:{}", mount.display()), commit.into()], log);
    edit?;
    unmount?;

    std::fs::remove_file(&src).map_err(|e| e.to_string())?;
    std::fs::copy(&one, iso_dir.join("sources").join("install.wim")).map_err(|e| e.to_string())?;
    std::fs::write(iso_dir.join("autounattend.xml"), unattend_xml(job)).map_err(|e| e.to_string())?;

    log("Writing the ISO...".into());
    run(&oscdimg.display().to_string(), &oscdimg_args(&iso_dir.display().to_string(), &job.output_iso), log)?;
    let _ = std::fs::remove_dir_all(&work);
    log(format!("Done: {}", job.output_iso));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> IsoJob {
        IsoJob {
            source_iso: "C:\\win.iso".into(),
            work_dir: "C:\\work".into(),
            output_iso: "C:\\out.iso".into(),
            edition_index: 6,
            local_account: Some("user".into()),
            bypass_hw_checks: true,
            computer_name: Some("A&B".into()),
            remove_appx: vec!["Microsoft.BingNews".into()],
            payload_dir: Some("C:\\pb".into()),
            offline_registry: vec![],
        }
    }

    #[test]
    fn parses_editions() {
        let t = "Details for image : D:\\sources\\install.wim\n\nIndex : 1\nName : Windows 11 Home\nDescription : x\n\nIndex : 6\nName : Windows 11 Pro\n";
        let e = parse_wim_info(t);
        assert_eq!(e, vec![Edition { index: 1, name: "Windows 11 Home".into() }, Edition { index: 6, name: "Windows 11 Pro".into() }]);
    }

    #[test]
    fn matches_whole_families_only() {
        let want = vec!["Microsoft.BingNews".to_string()];
        assert!(appx_matches("Microsoft.BingNews_4.5.0.0_neutral_~_8wekyb3d8bbwe", &want));
        assert!(!appx_matches("Microsoft.BingNewsExtra_1.0_neutral", &want));
        let list = parse_provisioned("PackageName : Microsoft.BingNews_4.5_x\nDisplayName : Bing\nPackageName : Other_1_x\n");
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn unattend_has_options() {
        let x = unattend_xml(&job());
        assert!(x.contains("A&amp;B"));
        assert!(x.contains("BypassTPMCheck") && x.contains("BypassCPUCheck"));
        assert!(x.contains("HideOnlineAccountScreens") && !x.contains("<Name>user</Name>") && !x.contains("<Password>"));
        assert!(x.contains("FirstLogonCommands") && x.contains("install.cmd"));
        assert!(x.contains(r"Control\BitLocker /v PreventDeviceEncryption") && x.matches("pass=\"specialize\"").count() == 1);
        let mut plain = job();
        plain.payload_dir = None;
        assert!(!unattend_xml(&plain).contains("PreventDeviceEncryption"));
        let mut j = job();
        j.bypass_hw_checks = false;
        j.local_account = None;
        j.computer_name = None;
        let x = unattend_xml(&j);
        assert!(!x.contains("LabConfig") && !x.contains("LocalAccount"));
    }

    #[test]
    fn maps_registry_paths_into_loaded_hives() {
        assert_eq!(offline_target(r"HKLM\SOFTWARE\Policies\X").as_deref(), Some(r"HKLM\APEXSOFT\Policies\X"));
        assert_eq!(offline_target(r"HKLM\SYSTEM\CurrentControlSet\Services\a").as_deref(), Some(r"HKLM\APEXSYS\ControlSet001\Services\a"));
        assert_eq!(offline_target(r"HKCU\Control Panel\Desktop").as_deref(), Some(r"HKLM\APEXUSER\Control Panel\Desktop"));
        assert_eq!(offline_target(r"HKCR\.cab").as_deref(), Some(r"HKLM\APEXSOFT\Classes\.cab"));
        assert_eq!(offline_target(r"HKU\S-1\x"), None);
        assert_eq!(offline_target(r"HKLM\SAM\x"), None);
        let op = RegOp { path: r"HKLM\SOFTWARE\A".into(), name: "v".into(), kind: "DWord".into(), value: "1".into() };
        assert_eq!(reg_add_args(&op).unwrap()[..5], ["add", r"HKLM\APEXSOFT\A", "/v", "v", "/t"]);
        assert!(reg_add_args(&RegOp { kind: "Binary".into(), ..op }).is_none());
    }

    #[test]
    fn plan_and_args() {
        assert!(plan_lines(&job()).iter().any(|l| l.contains("oscdimg")));
        assert!(oscdimg_args("C:\\w\\iso", "C:\\o.iso")[4].contains("etfsboot.com"));
    }
}
