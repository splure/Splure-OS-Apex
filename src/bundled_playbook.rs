//! The built-in Splure OS playbook, embedded in the exe.
use std::path::PathBuf;

pub const PLAYBOOK_JSON: &str = include_str!("../playbook/playbook.json");

const FILES: [(&str, &[u8]); 38] = [
    ("APPX-REMOVER.ps1", include_bytes!("../playbook/Executables/APPX-REMOVER.ps1")),
    ("ApexCommon.ps1", include_bytes!("../playbook/Executables/ApexCommon.ps1")),
    ("BackupServices.ps1", include_bytes!("../playbook/Executables/BackupServices.ps1")),
    ("CLEANER.ps1", include_bytes!("../playbook/Executables/CLEANER.ps1")),
    ("DefaultLayouts.xml", include_bytes!("../playbook/Executables/DefaultLayouts.xml")),
    ("DefenderOFF.ps1", include_bytes!("../playbook/Executables/DefenderOFF.ps1")),
    ("DeleteOnRestart.ps1", include_bytes!("../playbook/Executables/DeleteOnRestart.ps1")),
    ("DeviceTweaks.ps1", include_bytes!("../playbook/Executables/DeviceTweaks.ps1")),
    ("EDGE.ps1", include_bytes!("../playbook/Executables/EDGE.ps1")),
    ("FINALIZE.cmd", include_bytes!("../playbook/Executables/FINALIZE.cmd")),
    ("LayoutModification.json", include_bytes!("../playbook/Executables/LayoutModification.json")),
    ("LayoutModification.xml", include_bytes!("../playbook/Executables/LayoutModification.xml")),
    ("Licenses\\fluent-gtk-theme-gnu-gpl-v3.0.txt", include_bytes!("../playbook/Executables/Licenses/fluent-gtk-theme-gnu-gpl-v3.0.txt")),
    ("MinSudo.exe", include_bytes!("../playbook/Executables/MinSudo.exe")),
    ("NetworkPower.ps1", include_bytes!("../playbook/Executables/NetworkPower.ps1")),
    ("ONED.cmd", include_bytes!("../playbook/Executables/ONED.cmd")),
    ("OptionalFeatures.ps1", include_bytes!("../playbook/Executables/OptionalFeatures.ps1")),
    ("PowerSetup.ps1", include_bytes!("../playbook/Executables/PowerSetup.ps1")),
    ("RemoveEdge.ps1", include_bytes!("../playbook/Executables/RemoveEdge.ps1")),
    ("RemoveOneDrive.ps1", include_bytes!("../playbook/Executables/RemoveOneDrive.ps1")),
    ("RemoveUninstallEntry.ps1", include_bytes!("../playbook/Executables/RemoveUninstallEntry.ps1")),
    ("RemoveUpdateHealth.ps1", include_bytes!("../playbook/Executables/RemoveUpdateHealth.ps1")),
    ("RemoveWslLeftovers.ps1", include_bytes!("../playbook/Executables/RemoveWslLeftovers.ps1")),
    ("RunAsTi.reg", include_bytes!("../playbook/Executables/RunAsTi.reg")),
    ("STARTMENU.cmd", include_bytes!("../playbook/Executables/STARTMENU.cmd")),
    ("SetBasicWallpaper.ps1", include_bytes!("../playbook/Executables/SetBasicWallpaper.ps1")),
    ("UPDHEALTH.bat", include_bytes!("../playbook/Executables/UPDHEALTH.bat")),
    ("W10STARTMENU.ps1", include_bytes!("../playbook/Executables/W10STARTMENU.ps1")),
    ("W11STARTMENU.ps1", include_bytes!("../playbook/Executables/W11STARTMENU.ps1")),
    ("WinXMenu.ps1", include_bytes!("../playbook/Executables/WinXMenu.ps1")),
    ("detect-windows-build.ps1", include_bytes!("../playbook/Executables/detect-windows-build.ps1")),
    ("hosts", include_bytes!("../playbook/Executables/hosts")),
    ("laptop-desktop.bat", include_bytes!("../playbook/Executables/laptop-desktop.bat")),
    ("network.bat", include_bytes!("../playbook/Executables/network.bat")),
    ("ngen.ps1", include_bytes!("../playbook/Executables/ngen.ps1")),
    ("onedrive.bat", include_bytes!("../playbook/Executables/onedrive.bat")),
    ("settings.json", include_bytes!("../playbook/Executables/settings.json")),
    ("taskbar.bat", include_bytes!("../playbook/Executables/taskbar.bat")),
]; 

/// Writes the playbook's script folder under ProgramData and returns (playbook dir, scripts dir).
pub fn extract() -> Option<(PathBuf, PathBuf)> {
    let base = PathBuf::from(std::env::var_os("ProgramData")?).join("SplureOSApex").join("Playbook");
    let exe = base.join("Executables");
    for (name, bytes) in FILES {
        let path = exe.join(name);
        let same = std::fs::read(&path).is_ok_and(|b| b == bytes);
        if !same {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).ok()?;
            }
            std::fs::write(&path, bytes).ok()?;
        }
    }
    std::fs::write(base.join("playbook.json"), PLAYBOOK_JSON).ok()?;
    Some((base, exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_script_the_playbook_calls_is_bundled() {
        let doc: serde_json::Value = serde_json::from_str(PLAYBOOK_JSON).unwrap();
        let mut calls = 0;
        let scripts = FILES.iter().filter(|(n, _)| n.ends_with(".ps1") || n.ends_with(".bat")).map(|(_, b)| String::from_utf8_lossy(b).into_owned());
        let steps = doc["stages"].as_array().unwrap().iter().flat_map(|s| s["steps"].as_array().unwrap()).filter_map(|s| s["command"].as_str().map(String::from));
        for text in steps.chain(scripts) {
            for pre in [".\\", "%~dp0", "$PSScriptRoot\\", "%APEX_EXE%\\"] {
                for rest in text.split(pre).skip(1) {
                    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c)).collect();
                    // Programs aren't checked: the playbook downloads some of them.
                    let known = [".ps1", ".bat", ".cmd"].iter().any(|e| name.to_ascii_lowercase().ends_with(e));
                    if known {
                        calls += 1;
                        assert!(FILES.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)), "{name} is missing");
                    }
                }
            }
        }
        assert!(calls > 20, "{calls}");
    }
}
