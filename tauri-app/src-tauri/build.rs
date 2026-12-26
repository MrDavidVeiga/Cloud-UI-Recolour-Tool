use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=CLOUD_UI_BUILD_ID");
    println!("cargo:rerun-if-env-changed=CLOUD_UI_UPDATE_BRANCH");
    println!("cargo:rerun-if-env-changed=CLOUD_UI_RELEASE_CHANNEL");

    // Update channel, chosen at build time. The defaults are the
    // Veiga build exactly as before: files from `tauri-ui`, the
    // executable from the latest GitHub Release. The Cowplantcartel
    // build sets CLOUD_UI_UPDATE_BRANCH=cowplantcartel-base-ui and
    // CLOUD_UI_RELEASE_CHANNEL=cowplant, so it follows its own
    // branch and never offers the Veiga executable. A bad value
    // fails the build instead of silently shipping the wrong
    // channel.
    let update_branch = env_or_default("CLOUD_UI_UPDATE_BRANCH", "tauri-ui");
    let release_channel = env_or_default("CLOUD_UI_RELEASE_CHANNEL", "veiga");
    if !is_update_branch(&update_branch) {
        panic!(
            "CLOUD_UI_UPDATE_BRANCH must match [A-Za-z0-9._/-]+ without '..', \
             a leading '-' or '/', or a trailing '/': {update_branch:?}"
        );
    }
    if release_channel != "veiga" && release_channel != "cowplant" {
        panic!("CLOUD_UI_RELEASE_CHANNEL must be 'veiga' or 'cowplant': {release_channel:?}");
    }
    // Channel and branch must agree: setting only one of them would
    // ship a build that checks one branch while offering the other
    // channel's executable (or none).
    let consistent = match release_channel.as_str() {
        "veiga" => update_branch == "tauri-ui",
        _ => update_branch != "tauri-ui",
    };
    if !consistent {
        panic!(
            "CLOUD_UI_RELEASE_CHANNEL={release_channel} does not match \
             CLOUD_UI_UPDATE_BRANCH={update_branch}"
        );
    }
    println!("cargo:rustc-env=CLOUD_UI_UPDATE_BRANCH={update_branch}");
    println!("cargo:rustc-env=CLOUD_UI_RELEASE_CHANNEL={release_channel}");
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

fn env_or_default(name: &str, default: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => default.to_string(),
    }
}

fn is_update_branch(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'/' | b'-'))
        && !value.contains("..")
        && !value.starts_with('-')
        && !value.starts_with('/')
        && !value.ends_with('/')
}

fn is_build_id(value: &str) -> bool {
    (7..=64).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
