//! Zero-dependency Windows resource compilation script.
//!
//! Compiles `assets/app.rc` (application icon, side-by-side manifest, and
//! Win32 VERSIONINFO metadata) via Windows SDK `rc.exe` and links it into the
//! binary target. Gracefully emits a warning and skips if `rc.exe` is unavailable
//! or when cross-compiling from a host without the Windows SDK.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/road_thrash.ico");

    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let manifest_dir = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            println!("cargo:warning=CARGO_MANIFEST_DIR not set; skipping Windows resource embedding.");
            return;
        }
    };

    let assets_dir = manifest_dir.join("assets");
    let rc_file = assets_dir.join("app.rc");
    if !rc_file.is_file() {
        println!(
            "cargo:warning=Resource script not found at {}; skipping Windows resource embedding.",
            rc_file.display()
        );
        return;
    }

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_string());
    let sdk_arch = match target_arch.as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x64",
    };

    let rc_exe = match find_rc_exe(sdk_arch) {
        Some(path) => path,
        None => {
            println!(
                "cargo:warning=Windows SDK rc.exe not found; skipping icon/manifest/version resource embedding."
            );
            return;
        }
    };

    let out_dir = match env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            println!("cargo:warning=OUT_DIR not set; skipping Windows resource embedding.");
            return;
        }
    };

    let res_file = out_dir.join("app.res");
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/I")
        .arg(&assets_dir)
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status();

    match status {
        Ok(s) if s.success() && res_file.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        Ok(s) => {
            println!(
                "cargo:warning=rc.exe ({}) exited with status {}; skipping Windows resource embedding.",
                rc_exe.display(),
                s
            );
        }
        Err(e) => {
            println!(
                "cargo:warning=Failed to invoke rc.exe ({}): {}; skipping Windows resource embedding.",
                rc_exe.display(),
                e
            );
        }
    }
}

fn find_rc_exe(sdk_arch: &str) -> Option<PathBuf> {
    // 1. Check PATH first
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // 2. Search Windows Kits\10\bin\*\<arch>\rc.exe and pick the newest SDK version
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
        roots.push(PathBuf::from(pf86).join("Windows Kits").join("10").join("bin"));
    }
    let default_root = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if !roots.iter().any(|p| p == &default_root) {
        roots.push(default_root);
    }

    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for root in roots {
        let entries = match std::fs::read_dir(&root) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let ver_dir = entry.path();
            if !ver_dir.is_dir() {
                continue;
            }
            let ver_name = match ver_dir.file_name().and_then(|n| n.to_str()) {
                Some(s) => s,
                None => continue,
            };
            let candidate = ver_dir.join(sdk_arch).join("rc.exe");
            if !candidate.is_file() {
                continue;
            }
            let key = parse_version_key(ver_name);
            let replace = match &best {
                None => true,
                Some((best_key, _)) => key > *best_key,
            };
            if replace {
                best = Some((key, candidate));
            }
        }
    }

    best.map(|(_, path)| path)
}

fn parse_version_key(name: &str) -> Vec<u64> {
    name.split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect()
}
