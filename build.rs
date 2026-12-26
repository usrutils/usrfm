// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Tells the program which commit it was built from. Without Git it just does not know.

use std::path::Path;
use std::process::Command;

fn main() {
    #[cfg(windows)]
    resource();
    println!("cargo:rerun-if-env-changed=USRFM_COMMIT");
    println!("cargo:rerun-if-changed=build.rs");
    // Packagers build from an archive and can name the commit themselves.
    let given = std::env::var("USRFM_COMMIT").ok();
    let commit = given.or_else(|| {
        // An archive has none, and must not take the one of a folder around it.
        if !Path::new(".git").exists() {
            return None;
        }
        for file in [".git/HEAD", ".git/logs/HEAD"] {
            // Cargo would build again every time for a file that is missing.
            if Path::new(file).exists() {
                println!("cargo:rerun-if-changed={file}");
            }
        }
        let git = Command::new("git")
            .args(["log", "-1", "--format=%h, %cs"])
            .output()
            .ok()?;
        let text = String::from_utf8(git.stdout).ok()?;
        git.status.success().then(|| text.trim().to_string())
    });
    if let Some(commit) = commit.filter(|commit| !commit.is_empty()) {
        println!("cargo:rustc-env=USRFM_COMMIT={commit}");
    }
}

/// The icon and the version that Windows shows for usrfm.exe. GPUI takes icon 1 for its windows and
/// adds the manifest.
#[cfg(windows)]
fn resource() {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let icon = Path::new(&var("CARGO_MANIFEST_DIR")).join("assets/windows/usrfm.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let [major, minor] = ["MAJOR", "MINOR"].map(|part| var(&format!("CARGO_PKG_VERSION_{part}")));
    // 13.1.0-rwx in Cargo.toml is 13.1-rwx, see docs/versions.md.
    let number = if minor == "0" {
        major.clone()
    } else {
        format!("{major}.{minor}")
    };
    let version = format!("{number}-{}", var("CARGO_PKG_VERSION_PRE"));
    let text = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {major},{minor},0,0
PRODUCTVERSION {major},{minor},0,0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Arne K."
      VALUE "FileDescription", "usrfm"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "usrfm"
      VALUE "LegalCopyright", "Copyright 2026 Arne K., EUPL-1.2"
      VALUE "OriginalFilename", "usrfm.exe"
      VALUE "ProductName", "usrfm"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "/"),
    );
    let file = Path::new(&var("OUT_DIR")).join("usrfm.rc");
    std::fs::write(&file, text).expect("cannot write the resource file");
    embed_resource::compile(&file, embed_resource::NONE)
        .manifest_optional()
        .expect("cannot compile the resource file");
}
