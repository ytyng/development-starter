use std::time::{SystemTime, UNIX_EPOCH};

// Every app command (`generate_handler!` in lib.rs). Declaring them (the app manifest) puts them under
// the ACL: a window can call only the ones its capability (`capabilities/*.json`) allows with
// `allow-<kebab-case>`. Without the list every window could call every app command. When adding a
// command, add it here and to the capability of the window whose page invokes it;
// `tests/capabilities.test.mts` (`npm test`) checks both against generate_handler and the pages.
const APP_COMMANDS: &[&str] = &[
    "get_projects",
    "open_vscode",
    "open_astragal",
    "open_dagscape",
    "open_beckwell",
    "open_claude_desktop",
    "open_codex",
    "open_orca",
    "open_github",
    "open_github_prs",
    "get_open_vscode_project_paths",
    "get_settings",
    "set_show_window_on_launch",
    "set_launch_at_login",
    "set_hotkey",
    "get_user_config",
    "set_default_action",
    "set_action_in_menu",
    "hide_window",
    "about_info",
    "third_party_notices",
];

fn main() {
    emit_build_time();
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS)),
    )
    .expect("failed to run tauri-build");
}

/// Embeds the time of the build as `DEVELOPMENT_STARTER_BUILT_AT` (seconds since 1970, UTC), which the
/// About window shows in the local time zone of the machine that shows it.
fn emit_build_time() {
    // The convention of reproducible builds: when it is set, it stands for the time of the build.
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let built_at = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
        });
    println!("cargo:rustc-env=DEVELOPMENT_STARTER_BUILT_AT={built_at}");
    // Cargo runs this script again only when something it watches has changed, so a build that only
    // changed the sources would keep an old time. Watching a path that never exists runs it on every
    // release build. Development builds leave that out so that they are not recompiled every time;
    // their time can be old.
    if std::env::var("PROFILE").is_ok_and(|profile| profile == "release") {
        println!("cargo:rerun-if-changed=rerun-on-every-release-build");
    }
}
