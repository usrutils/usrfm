// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! Tells the program which commit it was built from. Without Git it just does not know.

use std::path::Path;
use std::process::Command;

fn main() {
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
