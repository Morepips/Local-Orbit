use std::{env, path::Path};

fn main() {
    let runtime = Path::new("resources/rea-runtime");
    let required = [
        runtime.join("node.exe"),
        runtime.join("mingit/cmd/git.exe"),
        runtime.join("mingit/LICENSE.txt"),
        runtime.join("python/python.exe"),
        runtime.join("python/python314.zip"),
        runtime.join("python/LICENSE.txt"),
        runtime.join("node_modules/rea-agents/scripts/rea.mjs"),
    ];
    let windows_release = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("PROFILE").as_deref() == Ok("release");
    if windows_release {
        for path in &required {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        assert!(
            required.iter().all(|path| path.is_file()),
            "Stage the Windows REA runtime with .github/scripts/stage-rea.ps1 before building a release."
        );
    }
    tauri_build::build();
}
