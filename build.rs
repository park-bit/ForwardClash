//! Embeds the app icon into the Windows executable.
//!
//! Shortcuts and the installer get the icon from `assets/brand/icon.ico` on
//! their own. Explorer still draws the executable file itself, which needs the
//! icon in a resource section. The resource compiler differs by toolchain
//! (`rc.exe` for MSVC, `windres` for GNU), so both are tried and a missing tool
//! is a warning, not a build failure.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/brand/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icon = manifest.join("assets").join("brand").join("icon.ico");
    if !icon.is_file() {
        println!("cargo:warning=app icon missing at {}", icon.display());
        return;
    }
    let Ok(out) = std::env::var("OUT_DIR") else {
        return;
    };
    let out = PathBuf::from(out);
    let script = out.join("app-icon.rc");
    let quoted = icon.to_string_lossy().replace('\\', "/");
    if std::fs::write(&script, format!("1 ICON \"{quoted}\"\n")).is_err() {
        println!("cargo:warning=cannot write the icon resource script");
        return;
    }

    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let tool_name = if msvc { "rc.exe" } else { "windres.exe" };
    let output = if msvc {
        out.join("app-icon.res")
    } else {
        out.join("app-icon.o")
    };
    let Some(tool) = find(tool_name) else {
        println!("cargo:warning={tool_name} not found, executable keeps the default icon");
        return;
    };

    let mut cmd = Command::new(&tool);
    if msvc {
        cmd.arg("/nologo").arg("/fo").arg(&output).arg(&script);
    } else {
        cmd.arg(&script)
            .arg("--output-format=coff")
            .arg("-o")
            .arg(&output);
    }
    match cmd.output() {
        Ok(result) if result.status.success() && output.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", output.display());
        }
        Ok(result) => println!(
            "cargo:warning=icon resource failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ),
        Err(err) => println!("cargo:warning=cannot run {}: {err}", tool.display()),
    }
}

/// Finds a tool on `PATH` or in the Windows SDK.
fn find(name: &str) -> Option<PathBuf> {
    let env_name = name.trim_end_matches(".exe").to_ascii_uppercase();
    if let Ok(explicit) = std::env::var(&env_name) {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let kits = Path::new(&std::env::var("ProgramFiles(x86)").ok()?)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    versions.sort();
    for version in versions.into_iter().rev() {
        let candidate = version.join("x64").join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
