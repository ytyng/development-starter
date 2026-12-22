//! Check for Updates… in the tray menu (tauri-plugin-updater, all in Rust: the webview has no updater
//! permission). There is no automatic check.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::menu::MenuItem;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_updater::UpdaterExt;

pub const MENU_ID: &str = "check-for-updates";
const RELEASE_IDENTIFIER: &str = "com.ytyng.development-starter";
const IDLE_LABEL: &str = "Check for Updates\u{2026}";
// The plugin has no timeout by default, so a stalled connection leaves the menu disabled for good.
// reqwest's timeout covers the whole request until the body is read, so the download one is long
// enough to finish on a slow line
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// The menu item doubles as the progress display: nothing else is on screen during the download,
/// and keeping it disabled stops a second run from starting
struct UpdateMenu {
    item: MenuItem<Wry>,
    busy: AtomicBool,
}

/// Queued to the main thread without waiting. `set_text` from another thread waits for the main
/// thread, and while the tray menu is open the event loop is inside the menu's tracking loop, so
/// that wait would hold up the download until the menu closes
fn show(app: &AppHandle, text: &str, enabled: bool) {
    let Some(state) = app.try_state::<UpdateMenu>() else {
        return;
    };
    let item = state.item.clone();
    let text = text.to_string();
    let _ = app.run_on_main_thread(move || {
        let _ = item.set_text(&text);
        let _ = item.set_enabled(enabled);
    });
}

pub fn menu_item(app: &AppHandle) -> tauri::Result<MenuItem<Wry>> {
    let item = MenuItem::with_id(app, MENU_ID, IDLE_LABEL, true, None::<&str>)?;
    app.manage(UpdateMenu {
        item: item.clone(),
        busy: AtomicBool::new(false),
    });
    Ok(item)
}

pub fn check(app: &AppHandle) {
    let Some(state) = app.try_state::<UpdateMenu>() else {
        return;
    };
    // Clicks queued before the item was disabled must not start a second run
    if state.busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // There is no window to put a sheet on (the main window hides when it loses the focus), so
        // the dialogs are free-standing system alerts. The item stays disabled until the result has
        // been read, so a second check cannot open another alert next to it
        let (title, text, kind) = match run(&app).await {
            Ok(None) => {
                finish(&app);
                return;
            }
            Ok(Some(text)) => ("You're up to date", text, MessageDialogKind::Info),
            Err(text) => (
                "Could not update development-starter",
                text,
                MessageDialogKind::Error,
            ),
        };
        show(&app, IDLE_LABEL, false);
        app.dialog().message(text).title(title).kind(kind).show({
            let app = app.clone();
            move |_| finish(&app)
        });
    });
}

fn finish(app: &AppHandle) {
    show(app, IDLE_LABEL, true);
    app.state::<UpdateMenu>()
        .busy
        .store(false, Ordering::Release);
}

/// `Ok(Some(text))` is the "up to date" message; `Ok(None)` needs no dialog
async fn run(app: &AppHandle) -> Result<Option<String>, String> {
    show(app, "Checking for Updates\u{2026}", false);

    // A side-by-side test build (another identifier, see AGENTS.md) keeps the release endpoint, and
    // installing would turn it into the released app
    if app.config().identifier != RELEASE_IDENTIFIER {
        return Err(format!(
            "This build ({}) does not install updates.",
            app.config().identifier
        ));
    }

    // Outside a bundle (a dev run) the plugin would take the executable's folder for the app and
    // replace it
    #[cfg(target_os = "macos")]
    if !std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .is_ok_and(|exe| in_app_bundle(&exe))
    {
        return Err("Updates can only be installed into development-starter.app.".into());
    }

    let update = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| format!("Could not check for updates: {e}"))?
        .check()
        .await
        .map_err(|e| format!("Could not check for updates: {e}"))?;
    let Some(mut update) = update else {
        let current = app.package_info().version.to_string();
        return Ok(Some(format!(
            "development-starter {current} is the newest version."
        )));
    };

    let question = format!(
        "development-starter {} is available. You have {}.\n\nDownload it, install it and restart development-starter now?",
        update.version, update.current_version
    );
    let dialog = app
        .dialog()
        .message(question)
        .title("A new version of development-starter is available")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Install and Restart".into(),
            "Later".into(),
        ));
    let install = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show())
        .await
        .unwrap_or(false);
    if !install {
        return Ok(None);
    }

    update.timeout = Some(DOWNLOAD_TIMEOUT);
    show(app, "Downloading Update\u{2026}", false);
    let mut received: u64 = 0;
    let mut shown_percent = None;
    // On Windows this does not return once the installer has started: the plugin starts the NSIS
    // installer (which starts development-starter again when it is done) and exits the process
    update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let Some(total) = total.filter(|t| *t > 0) else {
                    return;
                };
                let percent = (received * 100 / total).min(100);
                if shown_percent != Some(percent) {
                    shown_percent = Some(percent);
                    show(
                        app,
                        &format!("Downloading Update\u{2026} {percent}%"),
                        false,
                    );
                }
            },
            || show(app, "Installing Update\u{2026}", false),
        )
        .await
        .map_err(|e| {
            format!(
                "Could not install development-starter {}: {e}",
                update.version
            )
        })?;

    // Called off the main thread, this exits through the event loop: the single-instance socket is
    // removed before the new process starts, which would otherwise hand itself over to this one and
    // quit. restart() passes on the launch arguments; development-starter takes none
    app.restart();
}

/// Whether the executable is `<name>.app/Contents/MacOS/<executable>`
#[cfg(any(target_os = "macos", test))]
fn in_app_bundle(exe: &std::path::Path) -> bool {
    let Some(macos) = exe.parent() else {
        return false;
    };
    let Some(contents) = macos.parent() else {
        return false;
    };
    macos.file_name().is_some_and(|name| name == "MacOS")
        && contents.file_name().is_some_and(|name| name == "Contents")
        && contents
            .parent()
            .and_then(|bundle| bundle.extension())
            .is_some_and(|extension| extension == "app")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn in_app_bundle_accepts_the_executable_of_a_bundle() {
        let exe =
            Path::new("/Applications/development-starter.app/Contents/MacOS/development-starter");

        assert!(in_app_bundle(exe));
    }

    #[test]
    fn in_app_bundle_refuses_a_dev_build() {
        let exe = Path::new("/work/development-starter/src-tauri/target/debug/development-starter");

        assert!(!in_app_bundle(exe));
    }

    #[test]
    fn in_app_bundle_refuses_a_contents_folder_outside_a_bundle() {
        let exe = Path::new("/tmp/Contents/MacOS/development-starter");

        assert!(!in_app_bundle(exe));
    }
}
