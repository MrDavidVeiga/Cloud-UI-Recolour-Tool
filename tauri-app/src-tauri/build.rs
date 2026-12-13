use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=CLOUD_UI_BUILD_ID");
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let repo_root = manifest_dir.join("../..");
    println!(
        "cargo:rerun-if-changed={}",
        repo_root.join(".git/HEAD").display()
    );

    let from_env = std::env::var("CLOUD_UI_BUILD_ID").unwrap_or_default();
    let build_id = if is_build_id(&from_env) {
        from_env
    } else {
        Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|value| is_build_id(value))
            .unwrap_or_else(|| "unknown".to_string())
    };
    println!("cargo:rustc-env=CLOUD_UI_BUILD_ID={build_id}");
    tauri_build::build()
}

fn is_build_id(value: &str) -> bool {
    (7..=64).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
