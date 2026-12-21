use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=aue.rc");
    println!("cargo:rerun-if-changed=aue.manifest");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "gnu" {
        // MSVC resource compilation can be added via `embed-resource` when building under MSVC.
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let obj_path = out_dir.join("aue_res.o");

    let status = Command::new("windres")
        .args(["aue.rc", "-O", "coff", "-o"])
        .arg(&obj_path)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", obj_path.display());
        }
        Ok(s) => {
            println!(
                "cargo:warning=windres exited with {s}; skipping Windows PE resource embedding"
            );
        }
        Err(err) => {
            println!(
                "cargo:warning=windres unavailable ({err}); skipping Windows PE resource embedding"
            );
        }
    }
}
