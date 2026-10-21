use std::process::Command;

fn main() {
    let sha = std::env::var("VESPERA_GIT_SHA").ok().filter(|s| !s.is_empty()).or_else(|| {
        Command::new("git")
            .args(["rev-parse", "--short=7", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    });
    println!("cargo:rustc-env=VESPERA_GIT_SHA={}", sha.unwrap_or_else(|| "unknown".into()));
    let built = std::env::var("VESPERA_BUILD_TIME").unwrap_or_default();
    println!("cargo:rustc-env=VESPERA_BUILD_TIME={built}");
    println!("cargo:rerun-if-env-changed=VESPERA_GIT_SHA");
    println!("cargo:rerun-if-env-changed=VESPERA_BUILD_TIME");

    // rust-embed needs the folder to exist even when the frontend has not been built.
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(&dist);
    }
    println!("cargo:rerun-if-changed=../../web/dist");
}
