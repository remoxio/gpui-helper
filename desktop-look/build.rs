//! Linux, native builds: the helpers beside the app's programs, those whose toolkit's development files are there.
use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if !["linux", "freebsd"].contains(&os.as_str()) || env::var("TARGET").ok() != env::var("HOST").ok() {
        return;
    }
    // OUT_DIR is <profile>/build/desktop-look-<hash>/out, or <profile>/build/desktop-look/<hash>/out in newer Cargo.
    let out = env::var("OUT_DIR").unwrap();
    let Some(beside) = Path::new(&out).ancestors().find(|dir| dir.file_name().is_some_and(|name| name == "build")).and_then(Path::parent) else {
        return;
    };
    let helpers = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("helpers");
    println!("cargo:rerun-if-changed={}", helpers.display());
    for (which, library) in [("qt", "Qt6Widgets"), ("gtk", "gtk+-3.0"), ("adw", "libadwaita-1")] {
        let found = Command::new("pkg-config").args(["--exists", library]).status().is_ok_and(|status| status.success());
        if !found {
            continue;
        }
        match Command::new("sh").arg(helpers.join("build.sh")).arg(which).arg(beside).output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => println!("cargo:warning=desktop-look-{which} did not build: {}", String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("")),
            Err(err) => println!("cargo:warning=desktop-look-{which} did not build: {err}"),
        }
    }
}
