//! On Windows the program file gets its icon, so that Explorer, the taskbar and shortcuts show
//! it. The window itself gets the same picture in `main.rs`, on every system.

use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon/paneltrail.ico");
    let target = |key: &str| env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    let Some(compiler) = resource_compiler() else {
        println!(
            "cargo:warning=rc.exe of the Windows SDK was not found: the program file has no icon"
        );
        return;
    };
    let folder = PathBuf::from(target("CARGO_MANIFEST_DIR"));
    let icon = folder.join("assets").join("icon").join("paneltrail.ico");
    let out = PathBuf::from(target("OUT_DIR"));
    let script = out.join("paneltrail.rc");
    let quoted = icon.display().to_string().replace('\\', "\\\\");
    fs::write(&script, format!("1 ICON \"{quoted}\"\n")).expect("the resource script");
    let resources = out.join("paneltrail.res");
    let made = Command::new(&compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resources)
        .arg(&script)
        .status();
    match made {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", resources.display());
        }
        _ => println!("cargo:warning=rc.exe failed: the program file has no icon"),
    }
}

/// `rc.exe` of the newest Windows SDK, or the one named by `RC`.
fn resource_compiler() -> Option<PathBuf> {
    if let Some(named) = env::var_os("RC") {
        return Some(PathBuf::from(named));
    }
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits\\10\\bin");
    let mut found: Vec<PathBuf> = fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("x64").join("rc.exe"))
        .filter(|path| path.is_file())
        .collect();
    found.sort();
    found.pop()
}
