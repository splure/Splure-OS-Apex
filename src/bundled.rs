use std::path::PathBuf;

const FILES: [(&str, &[u8]); 3] = [
    (
        "Tools\\MinSudo.exe",
        include_bytes!("../assets/tools/MinSudo.exe"),
    ),
    (
        "Scripts\\enable-defender.ps1",
        include_bytes!("../assets/tools/enable-defender.ps1"),
    ),
    (
        "Scripts\\disable-defender.ps1",
        include_bytes!("../assets/tools/disable-defender.ps1"),
    ),
];

pub fn extract() {
    let Some(base) = std::env::var_os("ProgramData") else {
        return;
    };
    let dir = PathBuf::from(base).join("SplureOSApex").join("Data");
    for (name, bytes) in FILES {
        let path = dir.join(name);
        let same = std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64);
        if !same {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, bytes);
        }
    }
    std::env::set_var("SPLURE_APEX_DATA", &dir);
}
