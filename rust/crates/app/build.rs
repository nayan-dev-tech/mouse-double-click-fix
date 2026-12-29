#[path = "../core/src/icon.rs"]
mod icon;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    let roots = [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ];
    for root in &roots {
        let p = Path::new(root);
        if let Ok(entries) = fs::read_dir(p) {
            let mut versions: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|d| d.join("x64").join("rc.exe").exists())
                .collect();
            versions.sort();
            if let Some(latest) = versions.pop() {
                return Some(latest.join("x64").join("rc.exe"));
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../core/src/icon.rs");

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let ico_path = out_dir.join("app.ico");
    let ico_bytes = icon::build_ico(&[16, 32, 48], (34, 197, 94));
    fs::write(&ico_path, ico_bytes).expect("failed to write app.ico");

    let manifest_path = out_dir.join("app.manifest");
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="amd64" name="MouseDebouncer" type="win32"/>
  <description>Mouse Debouncer</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;
    fs::write(&manifest_path, manifest).expect("failed to write app.manifest");

    let rc_path = out_dir.join("app.rc");
    let rc_content = format!(
        r#"1 ICON "{ico}"
1 24 "{manifest}"

1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Mouse Debouncer"
      VALUE "FileDescription", "Left-click hardware bounce filter"
      VALUE "FileVersion", "1.0.0"
      VALUE "InternalName", "MouseDebouncer"
      VALUE "OriginalFilename", "MouseDebouncer.exe"
      VALUE "ProductName", "Mouse Debouncer"
      VALUE "ProductVersion", "1.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        ico = ico_path.display().to_string().replace('\\', "\\\\"),
        manifest = manifest_path.display().to_string().replace('\\', "\\\\"),
    );
    fs::write(&rc_path, rc_content).expect("failed to write app.rc");

    if let Some(rc_exe) = find_rc_exe() {
        let res_path = out_dir.join("app.res");
        let status = Command::new(rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .expect("failed to run rc.exe");
        if status.success() {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        } else {
            println!("cargo:warning=rc.exe exited with status {}", status);
        }
    } else {
        println!("cargo:warning=rc.exe not found; building without embedded icon/version resource");
    }
}
