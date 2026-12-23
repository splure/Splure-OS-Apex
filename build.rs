// The app's own catalog types and checker, so the build parses data/*.json
// exactly the way the exe will.
#[allow(dead_code)]
#[path = "src/data.rs"]
mod data;
#[allow(dead_code)]
#[path = "src/catalog_check.rs"]
mod catalog_check;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/splure.ico");
    validate_catalog();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/splure.ico")
        .set("ProductName", "Splure OS Apex")
        .set("FileDescription", "Splure OS Apex")
        .set("CompanyName", "Splure")
        .set_manifest(MANIFEST);
    res.compile().expect("failed to embed Windows resources");
}

fn validate_catalog() {
    for f in ["data", "src/data.rs", "src/catalog_check.rs"] {
        println!("cargo:rerun-if-changed={f}");
    }
    let read = |name: &str| {
        let path = format!("data/{name}");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("can't read {path}: {e}"))
    };
    let (tweaks, apps, config, presets) = (
        read("tweaks.json"),
        read("apps.json"),
        read("config.json"),
        read("presets.json"),
    );
    let errs = catalog_check::check(&catalog_check::Files {
        tweaks: &tweaks,
        apps: &apps,
        config: &config,
        presets: &presets,
    });
    if !errs.is_empty() {
        eprintln!("\nThe tweak catalog in data/ has {} problem(s):", errs.len());
        for e in &errs {
            eprintln!("  - {e}");
        }
        eprintln!();
        std::process::exit(1);
    }
}

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Splure.OSApex" version="1.0.0.0"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>
"#;
