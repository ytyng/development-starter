use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

mod about;
mod config;
mod files;
mod hotkey;
mod notices;
#[cfg(target_os = "macos")]
mod orca_rpc;
#[cfg(target_os = "macos")]
mod panel;
mod placement;
#[cfg(target_os = "macos")]
mod quit;
mod settings;
mod showing;
mod update;
mod user_config;
use config::DirectoryConfig;
use settings::Settings;
use showing::Showing;
use user_config::{UserConfig, UserConfigFile};

/// The label of the main window (the launcher; a panel on macOS)
#[cfg(target_os = "macos")]
pub(crate) const MAIN_WINDOW: &str = "main";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProjectItem {
    pub name: String,
    pub path: String,
    pub has_workspace_file: bool,
    pub is_git_repo: bool,
    pub modified_time: u64, // Unix timestamp (seconds since epoch)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppData {
    pub projects: Vec<ProjectItem>,
}

pub struct AppState {
    pub data: Mutex<Option<AppData>>,
    pub last_scan_time: Mutex<Option<SystemTime>>,
    pub scan_mutex: Mutex<()>, // For mutual exclusion of the scan
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub hotkey: Mutex<HotkeyState>,
    // Whether the main window could be made a panel. If not, it is shown and hidden as a normal
    // window
    pub is_panel: AtomicBool,
    pub showing: Mutex<Showing>,
}

#[derive(Default)]
pub struct HotkeyState {
    // The hotkey registered with the OS
    registered: Option<Shortcut>,
    // Why the hotkey in the settings could not be registered
    problem: Option<String>,
}

// Function that checks whether 30 seconds have passed
fn is_scan_needed(last_scan_time: &Mutex<Option<SystemTime>>) -> bool {
    let last_time = last_scan_time.lock().unwrap();
    match *last_time {
        Some(time) => {
            match time.elapsed() {
                Ok(elapsed) => elapsed >= Duration::from_secs(30),
                Err(_) => true, // If getting the time fails, decide that a scan is needed
            }
        }
        None => true, // The first run needs a scan
    }
}

// Function that runs the scan update in the background
// To avoid showing a white screen right after launch, the main window is created hidden and shown
// after the first page load completes.
// Once it has been shown by single-instance / Reopen / the hotkey / the tray, the automatic show
// does not bring back a window that was closed.
static MAIN_WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

// Moves the window to the monitor with the mouse cursor.
// The monitors and the cursor are read in points from AppKit, not from the Tauri API. The Tauri API
// returns values multiplied by a scale that differs per monitor, and on macOS in tauri-runtime-wry
// 2.10 and earlier work_area has y off by the height of the menu bar.
// The move also operates the NSWindow directly. Tauri's set_position is queued asynchronously on
// the main queue, so the show right after takes effect first, and the window shows for a moment at
// the original position. Unminimizing also starts from the original position, so call this before
// unminimize.
// AppKit is main-thread only, so call this from the main thread (it does nothing elsewhere)
#[cfg(target_os = "macos")]
fn move_to_cursor_monitor<R: Runtime>(window: &tauri::WebviewWindow<R>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSScreen, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let screens = NSScreen::screens(mtm);
    let Some(primary_height) = screens
        .firstObject()
        .map(|screen| screen.frame().size.height)
    else {
        return;
    };
    let flip = |rect: NSRect| {
        placement::Rect::from_appkit(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            primary_height,
        )
    };
    let monitors: Vec<placement::Monitor> = screens
        .iter()
        .map(|screen| placement::Monitor {
            bounds: flip(screen.frame()),
            work_area: flip(screen.visibleFrame()),
        })
        .collect();
    let mouse = NSEvent::mouseLocation();
    let cursor = (mouse.x, primary_height - mouse.y);
    let Ok(ns_window) = window.ns_window() else {
        return;
    };
    // SAFETY: the NSWindow pointer Tauri returns is autoreleased and valid during the current
    // autorelease pool.
    // It is used on the main thread and finished with inside this function
    let ns_window: &NSWindow = unsafe { &*ns_window.cast() };
    // Native full screen belongs to that screen's Space, so changing the position does not move it
    // to another screen
    if ns_window
        .styleMask()
        .contains(NSWindowStyleMask::FullScreen)
    {
        return;
    }
    let current = flip(ns_window.frame());
    if let Some(frame) = placement::place(&monitors, cursor, current) {
        let origin = NSPoint::new(frame.x, primary_height - (frame.y + frame.height));
        ns_window.setFrame_display(
            NSRect::new(origin, NSSize::new(frame.width, frame.height)),
            true,
        );
    }
}

// Windows's virtual screen is a single coordinate system of physical pixels across all monitors, so
// the Tauri API's values can be used as is
#[cfg(not(target_os = "macos"))]
fn move_to_cursor_monitor<R: Runtime>(window: &tauri::WebviewWindow<R>) {
    let rect = |position: tauri::PhysicalPosition<i32>, size: tauri::PhysicalSize<u32>| {
        placement::Rect {
            x: position.x as f64,
            y: position.y as f64,
            width: size.width as f64,
            height: size.height as f64,
        }
    };
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    let monitors: Vec<placement::Monitor> = monitors
        .iter()
        .map(|monitor| placement::Monitor {
            bounds: rect(*monitor.position(), *monitor.size()),
            work_area: rect(monitor.work_area().position, monitor.work_area().size),
        })
        .collect();
    let (Ok(cursor), Ok(position), Ok(size)) = (
        window.cursor_position(),
        window.outer_position(),
        window.outer_size(),
    ) else {
        return;
    };
    let current = rect(position, size);
    if let Some(frame) = placement::place(&monitors, (cursor.x, cursor.y), current) {
        if (frame.width, frame.height) != (current.width, current.height) {
            let _ = window.set_size(tauri::PhysicalSize::new(
                frame.width as u32,
                frame.height as u32,
            ));
        }
        let _ = window.set_position(tauri::PhysicalPosition::new(
            frame.x as i32,
            frame.y as i32,
        ));
    }
}

// When a GUI app without a console calls a console program (git and so on), Windows shows a console
// window on every call. CREATE_NO_WINDOW keeps it from showing
fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn on_main_thread(app: &AppHandle, task: impl FnOnce(&AppHandle) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || task(&handle));
}

// Shows the main window and receives key input. It uses AppKit, so call it from the main thread
fn show_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    move_to_cursor_monitor(&window);
    let _ = window.unminimize();
    if present(app, &window) {
        MAIN_WINDOW_SHOWN.store(true, Ordering::SeqCst);
    }
}

fn present(app: &AppHandle, window: &tauri::WebviewWindow) -> bool {
    #[cfg(target_os = "macos")]
    if app.state::<AppState>().is_panel.load(Ordering::SeqCst) {
        let Ok(ns_window) = window.ns_window() else {
            return false;
        };
        // SAFETY: this window was made a panel at launch and is not closed until the app quits.
        // This is the main thread
        unsafe { panel::show(ns_window) };
        let begun = app.state::<AppState>().showing.lock().unwrap().begin();
        if let Some(id) = begun {
            keep_keyboard(app, id);
        }
        return true;
    }
    let _ = app;
    let shown = window.show().is_ok();
    let _ = window.set_focus();
    shown
}

#[cfg(target_os = "macos")]
const KEY_VERIFICATIONS: u32 = 5;
#[cfg(target_os = "macos")]
const KEY_VERIFICATION_INTERVAL: Duration = Duration::from_millis(80);
#[cfg(target_os = "macos")]
const SIRI_WATCH_INTERVAL: Duration = Duration::from_millis(250);

// Keeps key input reaching the page while showing `id` lasts. What to do is decided by
// showing::watch_step.
// Even in the key window, all key input is thrown away unless the WebView is the first responder.
// This is checked a few times right after showing.
// After that it watches for Siri's input window. macOS 27 can show it inside the app at any time,
// and while it is shown it takes all key input
#[cfg(target_os = "macos")]
fn keep_keyboard(app: &AppHandle, id: u64) {
    let handle = app.clone();
    std::thread::spawn(move || {
        for tick in 0u32.. {
            let verifying_keys = tick < KEY_VERIFICATIONS;
            std::thread::sleep(if verifying_keys {
                KEY_VERIFICATION_INTERVAL
            } else {
                SIRI_WATCH_INTERVAL
            });
            if handle.state::<AppState>().showing.lock().unwrap().id() != id {
                return;
            }
            on_main_thread(&handle, move |app| {
                let Some(Ok(ns_window)) = app
                    .get_webview_window("main")
                    .map(|window| window.ns_window())
                else {
                    return;
                };
                // SAFETY: this window was made a panel at launch and is not closed until the app
                // quits. This is the main thread
                let keyboard = unsafe {
                    showing::Keyboard {
                        key_window: panel::is_key_window(ns_window),
                        reaches_page: panel::receives_keys(ns_window),
                        siri_input_window_up: panel::siri_input_window_up(),
                    }
                };
                let current = app.state::<AppState>().showing.lock().unwrap().id();
                match showing::watch_step(id, current, verifying_keys, keyboard) {
                    showing::WatchStep::Nothing => {}
                    // SAFETY: same as above
                    showing::WatchStep::HideSiriInputWindow => unsafe {
                        panel::hide_siri_input_windows()
                    },
                    // SAFETY: same as above
                    showing::WatchStep::TakeKeyboard => unsafe { panel::show(ns_window) },
                }
            });
        }
    });
}

fn show_main_window_initially(app: &AppHandle) {
    if MAIN_WINDOW_SHOWN.load(Ordering::SeqCst) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if !state.settings.lock().unwrap().show_window_on_launch {
        return;
    }
    show_main_window(app);
}

// Hides the main window. Key input goes back to the previous app. Call it from the main thread
fn hide_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    app.state::<AppState>().showing.lock().unwrap().end();
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    order_out(app, &window);
    let _ = window.emit("main-window-hidden", ());
}

#[cfg(target_os = "macos")]
fn order_out(app: &AppHandle, window: &tauri::WebviewWindow) {
    // Hiding the whole app also hides the settings window and the like, so while one is open only
    // the main window is removed
    let settings_open = is_app_window_open(app);
    if app.state::<AppState>().is_panel.load(Ordering::SeqCst) {
        if let Ok(ns_window) = window.ns_window() {
            // SAFETY: this window was made a panel at launch and is not closed until the app quits.
            // This is the main thread
            unsafe { panel::hide(ns_window, !settings_open) };
            return;
        }
    }
    let _ = window.hide();
    // A normal window is shown with the app activated, so removing the window alone does not return
    // key input to the previous app. Hide the whole app
    if !settings_open {
        let _ = app.hide();
    }
}

#[cfg(not(target_os = "macos"))]
fn order_out(_app: &AppHandle, window: &tauri::WebviewWindow) {
    let _ = window.hide();
}

// Called by the hotkey. If the window is shown but is not receiving key input, it takes key input
// again instead of hiding. Call it from the main thread
fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false) {
        hide_main_window(app);
    } else {
        show_main_window(app);
    }
}

// Unregisters the registered hotkey. true if it could be unregistered.
// If it could not, the registration remains with the OS, so it stays registered and the state is
// not put out of step
fn release_hotkey(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Some(shortcut) = state.hotkey.lock().unwrap().registered else {
        return true;
    };
    if let Err(error) = app.global_shortcut().unregister(shortcut) {
        eprintln!("Failed to unregister the hotkey: {}", error);
        return false;
    }
    state.hotkey.lock().unwrap().registered = None;
    true
}

// Registers a hotkey with the OS. Unregister the previous one with release_hotkey first
fn register_hotkey(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut().register(shortcut).map_err(|error| {
        eprintln!("Failed to register the hotkey: {}", error);
        format!(
            "{} could not be registered. Another application may be using it.",
            hotkey::label(&shortcut)
        )
    })?;
    app.state::<AppState>().hotkey.lock().unwrap().registered = Some(shortcut);
    Ok(())
}

// Registers the hotkey in the settings with the OS. If the registered one differs from the
// settings, it is unregistered.
// Registering and unregistering are processed on the main thread and waited for, so do not call
// this while holding a lock.
// The plugin calls the hotkey handler while holding its own lock, and takes the same lock for
// registering and unregistering, so do not call this from inside the work called from the handler
// (toggle_main_window and beyond). It freezes
fn apply_hotkey(app: &AppHandle) {
    let state = app.state::<AppState>();
    let wanted = state.settings.lock().unwrap().hotkey.clone();
    let current = state.hotkey.lock().unwrap().registered;
    let problem = match wanted.as_deref().map(hotkey::parse).transpose() {
        Ok(wanted) if wanted == current => None,
        Ok(wanted) => {
            if !release_hotkey(app) {
                Some("The previous hotkey could not be released.".to_string())
            } else {
                wanted.and_then(|new| register_hotkey(app, new).err())
            }
        }
        Err(reason) => {
            release_hotkey(app);
            Some(reason)
        }
    };
    state.hotkey.lock().unwrap().problem = problem;
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let about = MenuItem::with_id(
        app,
        "about",
        "About development-starter",
        true,
        None::<&str>,
    )?;
    let licenses = MenuItem::with_id(app, "licenses", "Third-Party Licenses", true, None::<&str>)?;
    let check_updates = update::menu_item(app)?;
    let show = MenuItem::with_id(app, "show", "Show development-starter", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings\u{2026}", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit development-starter", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &about,
            &licenses,
            &check_updates,
            &PredefinedMenuItem::separator(app)?,
            &show,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let tray = TrayIconBuilder::with_id("main")
        .tooltip("development-starter")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => on_main_thread(app, show_main_window),
            "settings" => on_main_thread(app, |app| show_app_window(app, &SETTINGS_WINDOW)),
            "about" => on_main_thread(app, |app| show_app_window(app, &ABOUT_WINDOW)),
            "licenses" => on_main_thread(app, |app| show_app_window(app, &LICENSES_WINDOW)),
            update::MENU_ID => update::check(app),
            "quit" => app.exit(0),
            _ => {}
        });
    // Make it a template image so its color follows the light or dark menu bar
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(tauri::include_image!("icons/tray-template.png"));
    // Windows has no template images, and a black-only image cannot be seen on a dark taskbar, so
    // show the app's icon.
    // Left click shows the window, and the menu comes up on right click (the convention of the
    // Windows tray)
    #[cfg(not(target_os = "macos"))]
    let tray = {
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
        let tray = tray
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    on_main_thread(tray.app_handle(), show_main_window);
                }
            });
        match app.default_window_icon() {
            Some(icon) => tray.icon(icon.clone()),
            None => tray,
        }
    };
    tray.build(app)?;
    Ok(())
}

/// A normal (non-panel) window that the tray menu opens: Settings, About and Third-Party Licenses.
struct AppWindow {
    label: &'static str,
    /// The SvelteKit route
    route: &'static str,
    title: &'static str,
    width: f64,
    height: f64,
    resizable: bool,
}

const SETTINGS_WINDOW: AppWindow = AppWindow {
    label: "settings",
    route: "settings",
    title: "development-starter Settings",
    width: 620.0,
    height: 560.0,
    resizable: false,
};

const ABOUT_WINDOW: AppWindow = AppWindow {
    label: "about",
    route: "about",
    title: "About development-starter",
    width: 360.0,
    height: 240.0,
    resizable: false,
};

const LICENSES_WINDOW: AppWindow = AppWindow {
    label: "licenses",
    route: "licenses",
    title: "Third-Party Licenses",
    width: 760.0,
    height: 600.0,
    resizable: true,
};

#[cfg(target_os = "macos")]
const APP_WINDOWS: [&AppWindow; 3] = [&SETTINGS_WINDOW, &ABOUT_WINDOW, &LICENSES_WINDOW];

// Shows the settings window and the like. A normal window: created when first opened, hidden on
// close and reused next time (when it was created on every open and destroyed, the closed windows'
// objects kept remaining). Call it from the main thread
fn show_app_window(app: &AppHandle, spec: &AppWindow) {
    // The main window shows in front of other windows, so leaving it shown would cover the settings
    // window
    hide_main_window(app);
    let window = match app.get_webview_window(spec.label) {
        Some(window) => {
            // The page from the previous opening remains, so make it reload the current settings
            // (`settings-shown` and so on)
            let _ = window.emit(&format!("{}-shown", spec.label), ());
            window
        }
        None => match build_app_window(app, spec) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("Failed to open the {} window: {}", spec.label, error);
                return;
            }
        },
    };
    let _ = window.unminimize();
    let _ = window.show();
    // It is a normal window, so activate the app and bring it to the front. It is not shown in the
    // Dock even while open.
    // Showing it in the Dock only while it is open (switching the ActivationPolicy) can leave it in
    // the Dock's "recent apps" after it is closed
    let _ = window.set_focus();
}

fn build_app_window(app: &AppHandle, spec: &AppWindow) -> tauri::Result<tauri::WebviewWindow> {
    let window = tauri::WebviewWindowBuilder::new(
        app,
        spec.label,
        tauri::WebviewUrl::App(spec.route.into()),
    )
    .title(spec.title)
    .inner_size(spec.width, spec.height)
    .resizable(spec.resizable)
    .maximizable(spec.resizable)
    .theme(Some(tauri::Theme::Dark))
    // Do not show a white screen until the page is drawn (the same color as the main window's
    // backgroundColor)
    .background_color(tauri::window::Color(0x10, 0x18, 0x28, 0xff))
    .build()?;
    let app_handle = app.clone();
    let this_window = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            // The whole app is hidden after this, so if the main window is shown, hide it first so
            // that no shown state remains
            hide_main_window(&app_handle);
            let _ = this_window.hide();
            // If the windows go away while the app stays active, key input reaches nowhere. Hide
            // the whole app to return it to the previous app.
            // Another of these windows that is still open would be hidden with the app, so keep the app then
            #[cfg(target_os = "macos")]
            if !is_app_window_open(&app_handle) {
                let _ = app_handle.hide();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = &app_handle;
        }
    });
    Ok(window)
}

/// Whether one of the normal windows (Settings, About, Third-Party Licenses) is still open: on screen
/// or minimized to the Dock (macOS reports a minimized window as not visible)
#[cfg(target_os = "macos")]
fn is_app_window_open(app: &AppHandle) -> bool {
    APP_WINDOWS.iter().any(|spec| {
        app.get_webview_window(spec.label).is_some_and(|window| {
            window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false)
        })
    })
}

// The current settings passed to the settings window
#[derive(Debug, Serialize)]
struct SettingsView {
    // The current hotkey. None when there is no setting and when the setting cannot be read (the
    // reason is in hotkey_problem)
    hotkey: Option<HotkeyView>,
    hotkey_problem: Option<String>,
    show_window_on_launch: bool,
    launch_at_login: bool,
}

#[derive(Debug, Serialize)]
struct HotkeyView {
    // The notation for display (`Ctrl+Option+Space`)
    label: String,
    #[serde(flatten)]
    combination: hotkey::Combination,
}

fn settings_view(app: &AppHandle) -> SettingsView {
    let state = app.state::<AppState>();
    let settings = state.settings.lock().unwrap().clone();
    let hotkey_problem = state.hotkey.lock().unwrap().problem.clone();
    SettingsView {
        hotkey: settings
            .hotkey
            .and_then(|text| hotkey::parse(&text).ok())
            .map(|shortcut| HotkeyView {
                label: hotkey::label(&shortcut),
                combination: hotkey::combination(&shortcut),
            }),
        hotkey_problem,
        show_window_on_launch: settings.show_window_on_launch,
        launch_at_login: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

// Changes and saves the settings. If they cannot be saved, the settings in effect are not changed
// either.
// The settings commands stay synchronous commands (main thread). What they save is a small local
// file, and moving them to another thread would race with the hotkey registration state read and
// written on the main thread
fn update_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut settings = state.settings.lock().unwrap();
    let mut changed = settings.clone();
    change(&mut changed);
    changed.save(&state.settings_path)?;
    *settings = changed;
    Ok(())
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    settings_view(&app)
}

#[tauri::command]
fn set_show_window_on_launch(app: AppHandle, enabled: bool) -> Result<SettingsView, String> {
    update_settings(&app, |settings| settings.show_window_on_launch = enabled)?;
    Ok(settings_view(&app))
}

#[tauri::command]
fn set_launch_at_login(app: AppHandle, enabled: bool) -> Result<SettingsView, String> {
    let autostart = app.autolaunch();
    let changed = if enabled {
        autostart.enable()
    } else {
        autostart.disable()
    };
    changed.map_err(|error| format!("Failed to change launch at login: {}", error))?;
    Ok(settings_view(&app))
}

// Changes the hotkey. If `combination` is None, it is removed.
// The new hotkey is registered before it is saved, so a combination the OS refused is not saved.
// If registering or saving fails, it goes back to the previous hotkey remaining in the settings
#[tauri::command]
fn set_hotkey(
    app: AppHandle,
    combination: Option<hotkey::Combination>,
) -> Result<SettingsView, String> {
    let text = combination.as_ref().map(hotkey::to_text);
    let wanted = text.as_deref().map(hotkey::parse).transpose()?;
    let current = app.state::<AppState>().hotkey.lock().unwrap().registered;
    if wanted != current {
        if !release_hotkey(&app) {
            return Err("The previous hotkey could not be released.".to_string());
        }
        if let Some(new) = wanted {
            if let Err(error) = register_hotkey(&app, new) {
                apply_hotkey(&app);
                return Err(error);
            }
        }
    }
    if let Err(error) = update_settings(&app, |settings| settings.hotkey = text) {
        apply_hotkey(&app);
        return Err(error);
    }
    app.state::<AppState>().hotkey.lock().unwrap().problem = None;
    Ok(settings_view(&app))
}

// The file changes by syncing with other machines or editing by hand, so it is not held in the state but
// read on every call. Like the settings commands these are synchronous (main thread), so that two
// rewrites do not overlap
fn user_config_file() -> UserConfigFile {
    UserConfigFile::new(config::home_dir())
}

#[tauri::command]
fn get_user_config() -> Result<UserConfig, String> {
    user_config_file().load()
}

#[tauri::command]
fn set_default_action(project_path: String, action: Option<String>) -> Result<UserConfig, String> {
    let file = user_config_file();
    file.set_default_action(&project_path, action.as_deref())?;
    file.load()
}

#[tauri::command]
fn set_action_in_menu(action: String, in_menu: bool) -> Result<UserConfig, String> {
    let file = user_config_file();
    file.set_action_in_menu(&action, in_menu)?;
    file.load()
}

// Hides the window from the frontend.
// The notification of losing the focus can arrive late, so that a window shown again in the
// meantime is not hidden, with `only_if_unfocused` it checks that there is no focus right now
#[tauri::command]
fn hide_window(app: AppHandle, only_if_unfocused: bool) {
    on_main_thread(&app, move |app| {
        let focused = app
            .get_webview_window("main")
            .is_some_and(|window| window.is_focused().unwrap_or(false));
        if only_if_unfocused && focused {
            return;
        }
        hide_main_window(app);
    });
}

fn update_scan_in_background(app_handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        if let Some(state) = app_handle.try_state::<AppState>() {
            // Mutual exclusion prevents the scan from running twice at once
            if let Ok(_guard) = state.scan_mutex.try_lock() {
                println!("Starting background scan...");

                match scan_workspace_folders() {
                    Ok(new_data) => {
                        // Update the data
                        if let Ok(mut data) = state.data.lock() {
                            *data = Some(new_data);
                            println!("Background scan completed successfully");
                        }

                        // Update the scan time
                        if let Ok(mut last_scan_time) = state.last_scan_time.lock() {
                            *last_scan_time = Some(SystemTime::now());
                        }
                    }
                    Err(e) => {
                        eprintln!("Background scan failed: {}", e);
                    }
                }
            } else {
                println!("Background scan skipped (already running)");
            }
        }
    });
}

#[tauri::command]
fn get_projects(app_handle: tauri::AppHandle, state: State<AppState>) -> Result<AppData, String> {
    println!("get_projects called");

    // Check whether 30 seconds have passed, and if so start a background scan
    if is_scan_needed(&state.last_scan_time) {
        println!("30 seconds have passed, starting background scan...");
        update_scan_in_background(app_handle);
    }

    let data = state.data.lock().unwrap();

    match &*data {
        Some(app_data) => {
            println!(
                "Returning app_data with {} projects",
                app_data.projects.len()
            );
            Ok(app_data.clone())
        }
        None => {
            println!("No data available in state");
            Err("No data available".to_string())
        }
    }
}

fn get_vscode_command() -> String {
    // Check whether code-insiders is available
    // if std::process::Command::new("which")
    //     .arg("code-insiders")
    //     .output()
    //     .map(|output| output.status.success())
    //     .unwrap_or(false)
    // {
    //     "code-insiders".to_string()
    // } else {
    //     "code".to_string()
    // }
    #[cfg(not(windows))]
    return "/opt/homebrew/bin/code-insiders".to_string();
    // bin\code.cmd is a batch file, and passing arguments goes through cmd.exe's interpretation.
    // Call the main exe directly
    #[cfg(windows)]
    {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let program_files = std::env::var("ProgramFiles").unwrap_or_default();
        find_command(
            &[
                &format!("{local}\\Programs\\Microsoft VS Code Insiders\\Code - Insiders.exe"),
                &format!("{local}\\Programs\\Microsoft VS Code\\Code.exe"),
                &format!("{program_files}\\Microsoft VS Code\\Code.exe"),
            ],
            "code.cmd",
        )
    }
}

// Where the app's installer (NSIS, per user) puts it: `%LOCALAPPDATA%\<app name>\<exe>`
#[cfg(windows)]
fn local_app_exe(app: &str, exe: &str) -> String {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    format!("{local}\\{app}\\{exe}")
}

fn get_git_remote_info(project_path: &str) -> Result<(String, String), String> {
    // Run git remote get-url origin
    let output = command("git")
        .arg("-C")
        .arg(project_path)
        .arg("remote")
        .arg("get-url")
        .arg("origin")
        .output()
        .map_err(|e| format!("Failed to execute git command: {}", e))?;

    if !output.status.success() {
        return Err("Git remote origin not found".to_string());
    }

    let remote_url = String::from_utf8(output.stdout)
        .map_err(|e| format!("Invalid UTF-8 in git remote URL: {}", e))?
        .trim()
        .to_string();

    // Parse the GitHub URL
    // SSH form: git@github.com:owner/repo.git
    // HTTPS form: https://github.com/owner/repo.git
    let (owner, repo) = if remote_url.starts_with("git@github.com:") {
        let path = remote_url.strip_prefix("git@github.com:").unwrap();
        let path = path.strip_suffix(".git").unwrap_or(path);
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() == 2 {
            (parts[0].to_string(), parts[1].to_string())
        } else {
            return Err("Invalid SSH GitHub URL format".to_string());
        }
    } else if remote_url.starts_with("https://github.com/") {
        let path = remote_url.strip_prefix("https://github.com/").unwrap();
        let path = path.strip_suffix(".git").unwrap_or(path);
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() == 2 {
            (parts[0].to_string(), parts[1].to_string())
        } else {
            return Err("Invalid HTTPS GitHub URL format".to_string());
        }
    } else {
        return Err("Unsupported remote URL format (only GitHub is supported)".to_string());
    };

    Ok((owner, repo))
}

#[tauri::command]
fn open_vscode(project_path: String, has_workspace_file: bool) -> Result<String, String> {
    let vscode_cmd = get_vscode_command();
    println!(
        "Opening VSCode ({}) for project: {}",
        vscode_cmd, project_path
    );

    if has_workspace_file {
        // Look for a .code-workspace file
        let entries = fs::read_dir(&project_path)
            .map_err(|e| format!("Failed to read project directory: {}", e))?;

        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext == "code-workspace")
                    .unwrap_or(false)
                {
                    return command(&vscode_cmd)
                        .arg(path.to_string_lossy().as_ref())
                        .spawn()
                        .map(|_| format!("VSCode ({}) opened with workspace file", vscode_cmd))
                        .map_err(|e| format!("Failed to launch VSCode: {}", e));
                }
            }
        }
    }

    // If no workspace file is found or has_workspace_file is false, open the folder
    command(&vscode_cmd)
        .arg(&project_path)
        .spawn()
        .map(|_| format!("VSCode ({}) opened with folder", vscode_cmd))
        .map_err(|e| format!("Failed to launch VSCode: {}", e))
}

// Returns the first candidate path that exists, or fallback if none does.
// A bundled app launched from the GUI does not inherit the shell's PATH, so CLIs must be given by
// full path.
// Candidates that are not absolute paths are not used. On Windows `/usr/local/bin/x` points at the
// root of the drive (`C:\usr\local\bin\x`), which can be a place where other users can put files.
fn find_command(candidates: &[&str], fallback: &str) -> String {
    for candidate in candidates {
        let path = std::path::Path::new(candidate);
        if path.is_absolute() && path.exists() {
            return candidate.to_string();
        }
    }
    fallback.to_string()
}

// Percent-encodes a URL query value.
// The path separator '/' is kept, since both claude:// and codex:// accept it raw.
fn encode_query_value(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    encoded
}

// Opens the URL with the app registered for its scheme (the default browser for https)
fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let opened = Command::new("open").arg(url).spawn().map(|_| ());
    #[cfg(not(target_os = "macos"))]
    let opened = tauri_plugin_opener::open_url(url, None::<&str>);
    opened.map_err(|e| format!("Failed to open {}: {}", url, e))
}

#[tauri::command]
fn open_astragal(project_path: String) -> Result<String, String> {
    println!("Opening Astragal for project: {}", project_path);
    // Installing the `astragal` command on the PATH is optional (done from the menu), so fall back
    // to the app's own binary so that it works even when not installed.
    // If it is already running, a new tab opens in the existing window through single-instance.
    #[cfg(not(windows))]
    let astragal = find_command(
        &[
            "/usr/local/bin/astragal",
            "/Applications/Astragal.app/Contents/MacOS/astragal",
        ],
        "astragal",
    );
    #[cfg(windows)]
    let astragal = find_command(&[&local_app_exe("Astragal", "astragal.exe")], "astragal");
    command(&astragal)
        .arg("--working-directory")
        .arg(&project_path)
        .spawn()
        .map(|_| "Astragal opened".to_string())
        .map_err(|e| format!("Failed to launch Astragal: {}", e))
}

// Dagscape's CLI starts a new process through LaunchServices (`open -n`) and ends right away, so
// wait for the exit status and report a failure to the screen. Move it to spawn_blocking so the UI
// is not blocked while waiting.
#[tauri::command]
async fn open_dagscape(project_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        println!("Opening Dagscape for project: {}", project_path);
        if !std::path::Path::new(&project_path).join(".git").exists() {
            return Err(format!("Not a git repository: {}", project_path));
        }
        // Installing the `dagscape` command on the PATH is optional (done from the menu).
        // Without it, launching the binary inside the .app directly would make Dagscape ignore `--`
        // and drop the path, and it would become a child process of this app, so launch it with
        // open as the CLI does.
        #[cfg(not(windows))]
        let output = {
            let cli = "/usr/local/bin/dagscape";
            if std::path::Path::new(cli).exists() {
                // Put `--` in between so that a directory name starting with `-` is not taken as an
                // option
                Command::new(cli).arg("--").arg(&project_path).output()
            } else {
                Command::new("/usr/bin/open")
                    .args(["-n", "-a", "Dagscape", "--args"])
                    .arg(&project_path)
                    .output()
            }
        };
        #[cfg(windows)]
        let output = command("dagscape").arg("--").arg(&project_path).output();
        let output = output.map_err(|e| format!("Failed to launch Dagscape: {}", e))?;
        if !output.status.success() {
            return Err(format!(
                "Failed to launch Dagscape: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok("Dagscape opened".to_string())
    })
    .await
    .map_err(|e| format!("Failed to launch Dagscape: {}", e))?
}

#[tauri::command]
fn open_beckwell(project_path: String) -> Result<String, String> {
    println!("Opening Beckwell for project: {}", project_path);
    #[cfg(not(windows))]
    let beckwell = find_command(&["/usr/local/bin/beckwell"], "beckwell");
    #[cfg(windows)]
    let beckwell = "beckwell".to_string();
    // Passing a directory argument opens a new chat tab with that directory as the cwd
    command(&beckwell)
        .arg(&project_path)
        .spawn()
        .map(|_| "Beckwell opened".to_string())
        .map_err(|e| format!("Failed to launch Beckwell: {}", e))
}

#[tauri::command]
fn open_claude_desktop(project_path: String) -> Result<String, String> {
    println!("Opening Claude Desktop for project: {}", project_path);
    let url = format!(
        "claude://code/new?folder={}",
        encode_query_value(&project_path)
    );
    open_url(&url)?;
    Ok("Claude Desktop opened".to_string())
}

// ChatGPT.app (bundle id: com.openai.codex) handles the codex:// scheme.
// `codex://threads/new?path=<absolute path>` opens a new thread with that folder as its working
// location.
// There is no public documentation; this behavior was confirmed from the deep link parsing in the
// JS bundled with the app.
#[tauri::command]
fn open_codex(project_path: String) -> Result<String, String> {
    println!("Opening Codex for project: {}", project_path);
    let url = format!(
        "codex://threads/new?path={}",
        encode_query_value(&project_path)
    );
    open_url(&url)?;
    Ok("Codex opened".to_string())
}

fn get_orca_command() -> String {
    #[cfg(not(windows))]
    return find_command(&["/usr/local/bin/orca", "/opt/homebrew/bin/orca"], "orca");
    #[cfg(windows)]
    return "orca".to_string();
}

// Choose the terminal with the latest output = the one used most recently
fn latest_connected_terminal(terminals: &serde_json::Value) -> Option<String> {
    terminals
        .as_array()?
        .iter()
        .filter(|t| t["connected"].as_bool() == Some(true))
        .max_by_key(|t| t["lastOutputAt"].as_u64().unwrap_or(0))?["handle"]
        .as_str()
        .map(|s| s.to_string())
}

// Makes the project's worktree active in Orca's UI.
// The Orca CLI has no command to select a worktree directly, but `terminal switch` moves the UI to
// the worktree the terminal belongs to (navigated: true in the response).
// For a worktree with no live terminal, `terminal create --focus` creates a terminal and moves to
// it.
fn activate_orca_worktree(orca: &str, project_path: &str) -> Result<(), String> {
    let selector = format!("path:{}", project_path);
    let output = command(orca)
        .args(["terminal", "list", "--worktree", &selector, "--json"])
        .output()
        .map_err(|e| format!("Failed to run orca terminal list: {}", e))?;
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid JSON from orca terminal list: {}", e))?;
    if json["ok"].as_bool() != Some(true) {
        return Err(format!("orca terminal list failed: {}", json["error"]));
    }
    let Some(handle) = latest_connected_terminal(&json["result"]["terminals"]) else {
        let output = command(orca)
            .args(["terminal", "create", "--worktree", &selector, "--focus", "--json"])
            .output()
            .map_err(|e| format!("Failed to run orca terminal create: {}", e))?;
        if !output.status.success() {
            return Err(format!(
                "orca terminal create failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        return Ok(());
    };
    let output = command(orca)
        .args(["terminal", "switch", "--terminal", &handle, "--json"])
        .output()
        .map_err(|e| format!("Failed to run orca terminal switch: {}", e))?;
    // Even when the UI cannot move, it can return navigated: false with ok: true, so look at the
    // result of the move
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid JSON from orca terminal switch: {}", e))?;
    if json["result"]["focus"]["navigated"].as_bool() != Some(true) {
        return Err(format!("orca terminal switch did not navigate: {}", json));
    }
    Ok(())
}

// Moves this project to the top of Orca's project list (Recent order).
// orca-recently calls `orca` internally, but the PATH of an app launched from the GUI may not have
// orca, so the full path is passed in ORCA_CLI_COMMAND.
// Also, the shebang is `/usr/bin/env python3`, and with the GUI's PATH (/usr/bin:/bin:...) the
// Python 3.9 bundled with macOS is chosen, and the `dict | None` type annotation raises a
// TypeError.
// Homebrew is added to the front of the PATH so that its python3 is found first.
#[cfg(unix)]
fn move_orca_project_to_top(orca: &str, project_path: &str) -> Result<(), String> {
    let script = config::home_dir().join("home-files/bin/orca-recently");
    let path = format!(
        "/opt/homebrew/bin:/usr/local/bin:{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let output = Command::new(&script)
        .arg(project_path)
        .env("PATH", path)
        .env("ORCA_CLI_COMMAND", orca)
        .output()
        .map_err(|e| format!("Failed to run {:?}: {}", script, e))?;
    if !output.status.success() {
        return Err(format!(
            "orca-recently failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

// orca-recently is a script run through its shebang, which Windows cannot run as is
#[cfg(not(unix))]
fn move_orca_project_to_top(_orca: &str, _project_path: &str) -> Result<(), String> {
    Ok(())
}

// Checks whether a repository at this path is registered in Orca.
// Decides by whether the output of `orca repo list --json` contains `"<project_path>"` (with double
// quotes on both sides).
// Path values in JSON are enclosed in double quotes, so matching up to the closing quote avoids
// false positives from prefix matches (e.g. /foo/bar and /foo/bar-2).
fn is_orca_repo_registered(project_path: &str) -> bool {
    let output = match command(get_orca_command())
        .args(["repo", "list", "--json"])
        .output()
    {
        Ok(output) => output,
        Err(_) => return false,
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.contains(&format!("\"{}\"", project_path))
}

// Starts Orca and waits until the runtime responds (returns immediately if it is already running).
// If this fails, the following repo add also fails and the root cause is hard to see, so check the
// exit status and stop.
fn launch_orca(orca: &str) -> Result<(), String> {
    let output = command(orca)
        .arg("open")
        .output()
        .map_err(|e| format!("Failed to launch Orca: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "orca open failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn add_orca_repo(orca: &str, project_path: &str) -> Result<(), String> {
    let output = command(orca)
        .args(["repo", "add", "--path", project_path, "--json"])
        .output()
        .map_err(|e| format!("Failed to register repo to Orca: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "orca repo add failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

// Makes the running Orca open the project with the CLI only. The return value is whether it was
// registered already
fn open_orca_project_with_cli(orca: &str, project_path: &str) -> Result<bool, String> {
    // Register it if it is not registered (repo add is idempotent, but check first to avoid
    // needless changes).
    let registered = is_orca_repo_registered(project_path);
    if !registered {
        add_orca_repo(orca, project_path)?;
    }
    // Bringing to the front and reordering are auxiliary, so even if they fail, launching Orca
    // itself counts as a success.
    if let Err(e) = activate_orca_worktree(orca, project_path) {
        eprintln!("{}", e);
    }
    if let Err(e) = move_orca_project_to_top(orca, project_path) {
        eprintln!("{}", e);
    }
    Ok(registered)
}

#[cfg(target_os = "macos")]
fn list_orca_repos_with_rpc() -> Result<(orca_rpc::Client, serde_json::Value), String> {
    let client = orca_rpc::Client::load()?;
    let repos = client.call("repo.list", serde_json::json!({}))?;
    Ok((client, repos))
}

// Does the same as open_orca_project_with_cli by RPC.
// If an RPC along the way fails, only that step is redone with the CLI (for when an Orca update
// changes the RPC).
// But terminal.focus / create are not redone after a failure once sent, because redoing them could
// create the terminal twice
#[cfg(target_os = "macos")]
fn open_orca_project_with_rpc(
    client: &orca_rpc::Client,
    repos: &serde_json::Value,
    orca: &str,
    project_path: &str,
) -> Result<bool, String> {
    let registered = orca_rpc::repo_is_registered(repos, project_path);
    if !registered {
        if let Err(e) = client.call("repo.add", serde_json::json!({ "path": project_path })) {
            eprintln!("{}; retrying with the orca CLI", e);
            add_orca_repo(orca, project_path)?;
        }
    }
    if let Err(e) = activate_orca_worktree_with_rpc(client, orca, project_path) {
        eprintln!("{}", e);
    }
    if let Err(e) = move_orca_project_to_top_with_rpc(client, project_path) {
        eprintln!("{}; retrying with orca-recently", e);
        if let Err(e) = move_orca_project_to_top(orca, project_path) {
            eprintln!("{}", e);
        }
    }
    Ok(registered)
}

// The RPC version of activate_orca_worktree
#[cfg(target_os = "macos")]
fn activate_orca_worktree_with_rpc(
    client: &orca_rpc::Client,
    orca: &str,
    project_path: &str,
) -> Result<(), String> {
    let selector = format!("path:{}", project_path);
    let listed = match client.call(
        "terminal.list",
        serde_json::json!({ "worktree": selector, "includeVisualLayouts": false }),
    ) {
        Ok(listed) => listed,
        Err(e) => {
            eprintln!("{}; retrying with the orca CLI", e);
            return activate_orca_worktree(orca, project_path);
        }
    };
    // Reading a list whose shape changed as "no terminal" would create a terminal every time it is
    // opened
    if !listed["terminals"].is_array() {
        eprintln!("terminal.list returned no terminals array; retrying with the orca CLI");
        return activate_orca_worktree(orca, project_path);
    }
    let Some(handle) = latest_connected_terminal(&listed["terminals"]) else {
        let created = client.call(
            "terminal.create",
            serde_json::json!({ "worktree": selector, "focus": true, "presentation": "focused" }),
        )?;
        if created["terminal"]["handle"].as_str().is_none() {
            return Err(format!("terminal.create returned no handle: {}", created));
        }
        return Ok(());
    };
    let focused = client.call(
        "terminal.focus",
        serde_json::json!({ "terminal": handle, "navigation": "host" }),
    )?;
    if focused["focus"]["navigated"].as_bool() != Some(true) {
        return Err(format!("terminal.focus did not navigate: {}", focused));
    }
    Ok(())
}

// The RPC version of move_orca_project_to_top (orca-recently).
// Orca can silently drop items it does not know, so check that the written value can be read back
#[cfg(target_os = "macos")]
fn move_orca_project_to_top_with_rpc(
    client: &orca_rpc::Client,
    project_path: &str,
) -> Result<(), String> {
    let selector = format!("path:{}", project_path);
    let stamp = orca_rpc::now_millis();
    client.call(
        "worktree.set",
        serde_json::json!({ "worktree": selector, "lastActivityAt": stamp }),
    )?;
    let shown = client.call("worktree.show", serde_json::json!({ "worktree": selector }))?;
    let actual = shown["worktree"]["lastActivityAt"].as_u64();
    if actual != Some(stamp) {
        return Err(format!(
            "worktree.set did not update lastActivityAt: {:?}, expected {}",
            actual, stamp
        ));
    }
    Ok(())
}

// Orca on macOS keeps running after all its windows are closed, and also answers RPCs. Sending
// terminal.focus during that time fails, and the window later opened by `open -a Orca` shows the
// previous worktree. So, as `orca open` does, check whether a window is shown, and if not, have
// `orca open` show one
#[cfg(target_os = "macos")]
fn orca_window_is_available(client: &orca_rpc::Client) -> bool {
    match client.call("status.get", serde_json::Value::Null) {
        Ok(status) => orca_rpc::desktop_window_is_available(&status),
        Err(e) => {
            eprintln!("{}", e);
            false
        }
    }
}

// To a running Orca, RPCs are sent directly to the socket without the CLI (the CLI takes 0.6–1.5
// seconds per call).
// If there is no response, Orca is started and it tries again, and if the RPC still cannot be used,
// it is done with the CLI.
#[cfg(target_os = "macos")]
fn open_orca_project(orca: &str, project_path: &str) -> Result<bool, String> {
    match list_orca_repos_with_rpc() {
        Ok((client, repos)) => {
            if !orca_window_is_available(&client) {
                launch_orca(orca)?;
            }
            return open_orca_project_with_rpc(&client, &repos, orca, project_path);
        }
        Err(e) => eprintln!("Orca runtime did not respond ({}); launching Orca", e),
    }
    launch_orca(orca)?;
    match list_orca_repos_with_rpc() {
        Ok((client, repos)) => open_orca_project_with_rpc(&client, &repos, orca, project_path),
        Err(e) => {
            eprintln!("Orca RPC failed ({}); falling back to the orca CLI", e);
            open_orca_project_with_cli(orca, project_path)
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn open_orca_project(orca: &str, project_path: &str) -> Result<bool, String> {
    launch_orca(orca)?;
    open_orca_project_with_cli(orca, project_path)
}

// Opens the project in Orca.
// Orca has no CLI command to "open a window for a specific repository", so it is handled by the
// flow (1) if Orca is not running, start it and wait for the runtime, (2) register it if not
// registered, (3) make the worktree active and move it to the top of the Recent order, (4) bring
// Orca to the front (open_orca_project).
// orca open and repo list/add are external process calls that can block, so this is an async
// command that moves them to a dedicated thread with spawn_blocking.
#[tauri::command]
async fn open_orca(project_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        println!("Opening Orca for project: {}", project_path);
        let orca = get_orca_command();

        // Orca handles only git repositories, so a directory without .git is rejected.
        // The frontend also disables the button, but the command can receive any path, so the
        // backend also checks defensively.
        if !std::path::Path::new(&project_path).join(".git").exists() {
            return Err(format!("Not a git repository: {}", project_path));
        }

        let registered = open_orca_project(&orca, &project_path)?;

        // Show Orca in front (to bring it to the front when it is already running in the
        // background).
        #[cfg(target_os = "macos")]
        let _ = Command::new("open").args(["-a", "Orca"]).spawn();

        Ok(if registered {
            "Opened Orca (already registered)".to_string()
        } else {
            "Registered repo and opened Orca".to_string()
        })
    })
    .await
    .map_err(|e| format!("Failed to run open_orca task: {}", e))?
}

#[tauri::command]
fn open_github(project_path: String) -> Result<String, String> {
    println!("Opening GitHub for project: {}", project_path);

    match get_git_remote_info(&project_path) {
        Ok((owner, repo)) => {
            let github_url = format!("https://github.com/{}/{}", owner, repo);

            open_url(&github_url).map(|_| format!("Opened GitHub page: {}", github_url))
        }
        Err(e) => {
            // If git remote cannot be obtained, fall back to getting the project name from the path
            let project_name = std::path::Path::new(&project_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown");

            println!("Failed to get git remote info: {}, using fallback", e);
            let fallback_url = format!("https://github.com/ytyng/{}", project_name);

            open_url(&fallback_url)
                .map(|_| format!("Opened GitHub page (fallback): {}", fallback_url))
        }
    }
}

#[tauri::command]
fn open_github_prs(project_path: String) -> Result<String, String> {
    println!("Opening GitHub PRs for project: {}", project_path);

    match get_git_remote_info(&project_path) {
        Ok((owner, repo)) => {
            let github_url = format!("https://github.com/{}/{}/pulls", owner, repo);

            open_url(&github_url).map(|_| format!("Opened GitHub PRs: {}", github_url))
        }
        Err(e) => {
            // If git remote cannot be obtained, fall back to getting the project name from the path
            let project_name = std::path::Path::new(&project_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown");

            println!("Failed to get git remote info: {}, using fallback", e);
            let fallback_url = format!("https://github.com/ytyng/{}/pulls", project_name);

            open_url(&fallback_url)
                .map(|_| format!("Opened GitHub PRs (fallback): {}", fallback_url))
        }
    }
}

// Gets the set of root paths of the projects currently open in VSCode.
// lsof lists the cwd of the VSCode processes and the .code-workspace files they have open, and
// the app maps those to the project roots under the scanned directories.
// ps does not have the workspace path in its arguments, and AppleScript needs the accessibility
// permission and is unreliable, so lsof is used.
#[cfg(unix)]
fn get_open_vscode_paths(scan_dirs: &[PathBuf]) -> HashSet<String> {
    let mut open_paths = HashSet::new();
    // Match both the stable version (Visual Studio Code.app) and the Insiders version (Visual
    // Studio Code - Insiders.app) to get the PIDs of the VSCode processes
    let pgrep_output = match Command::new("pgrep")
        .arg("-f")
        .arg("Visual Studio Code")
        .output()
    {
        Ok(output) => output,
        Err(_) => return open_paths,
    };
    let pids = String::from_utf8_lossy(&pgrep_output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(",");
    if pids.is_empty() {
        return open_paths;
    }
    // Get the fds and file names with lsof's machine-readable output (-F fn).
    // lsof prints partial output even if some PIDs have gone, so the status is not checked.
    let lsof_output = match Command::new("lsof")
        .arg("-p")
        .arg(&pids)
        .arg("-Ffn")
        .output()
    {
        Ok(output) => output,
        Err(_) => return open_paths,
    };
    let text = String::from_utf8_lossy(&lsof_output.stdout);
    // Prepare a "<scan_dir>/" prefix for each scan_dir
    let prefixes: Vec<String> = scan_dirs
        .iter()
        .map(|dir| format!("{}/", dir.to_string_lossy()))
        .collect();
    let mut current_fd = String::new();
    for line in text.lines() {
        if let Some(fd) = line.strip_prefix('f') {
            current_fd = fd.to_string();
        } else if let Some(name) = line.strip_prefix('n') {
            // Only the cwd (a window opened on a folder) or an open .code-workspace file (a window
            // opened on a workspace) is considered
            let is_cwd = current_fd == "cwd";
            let is_workspace_file = name.ends_with(".code-workspace");
            if !is_cwd && !is_workspace_file {
                continue;
            }
            // If it is under a scan_dir, register the first path component as a project root
            for prefix in &prefixes {
                if let Some(rest) = name.strip_prefix(prefix.as_str()) {
                    if let Some(project) = rest.split('/').next() {
                        if !project.is_empty() {
                            open_paths.insert(format!("{}{}", prefix, project));
                        }
                    }
                    break;
                }
            }
        }
    }
    open_paths
}

// Windows has no pgrep / lsof and no easy way to read another process's cwd, so return nothing
#[cfg(not(unix))]
fn get_open_vscode_paths(_scan_dirs: &[PathBuf]) -> HashSet<String> {
    HashSet::new()
}

// Tauri command that returns the list of root paths of the projects open in VSCode.
// The frontend calls it asynchronously after drawing the project list, and when the result comes
// back it changes the text color of those projects.
// A synchronous command runs on the main thread, and the UI could freeze while pgrep/lsof are
// spawned, so this is an async command that moves the blocking work to a dedicated thread with
// spawn_blocking.
#[tauri::command]
async fn get_open_vscode_project_paths() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(|| {
        let scan_dirs = DirectoryConfig::get_all_scan_dirs();
        get_open_vscode_paths(&scan_dirs).into_iter().collect()
    })
    .await
    .unwrap_or_default()
}

fn scan_workspace_folders() -> Result<AppData, String> {
    let mut projects = Vec::new();

    // Join the workspace directory and the home-files directory as the directories to scan
    let scan_dirs = DirectoryConfig::get_all_scan_dirs();

    // Scan the subdirectories in the directory
    for scan_dir in scan_dirs {
        if !scan_dir.exists() {
            println!("Scan directory does not exist: {:?}", scan_dir);
            continue;
        }

        println!("Scanning directory: {:?}", scan_dir);

        let entries = fs::read_dir(&scan_dir)
            .map_err(|e| format!("Failed to read directory: {}", e))?;

        for entry in entries {
            let entry = entry.map_err(|e| format!("Failed to read directory entry: {}", e))?;
            let path = entry.path();

            if path.is_dir() {
                // Exclude directories starting with a dot
                if let Some(file_name) = path.file_name() {
                    if let Some(name_str) = file_name.to_str() {
                        if !name_str.starts_with('.') {
                            if let Some(project_item) = create_project_item(&path) {
                                projects.push(project_item);
                            }
                        }
                    }
                }
            }
        }
    }

    // Sort by modification time (newest first)
    projects.sort_by(|a, b| b.modified_time.cmp(&a.modified_time));

    println!("Found {} projects total", projects.len());

    Ok(AppData { projects })
}

fn create_project_item(path: &PathBuf) -> Option<ProjectItem> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Unknown")
        .to_string();

    // Check whether there is a .code-workspace file
    let has_workspace_file = fs::read_dir(path)
        .map(|entries| {
            entries.filter_map(|e| e.ok()).any(|e| {
                e.path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext == "code-workspace")
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);

    // Check whether it is a git repository.
    // A normal repository has a .git directory and a worktree / submodule has a .git file, so
    // decide by the existence of .git regardless of its kind. Orca handles only git repositories,
    // so the frontend uses this to decide whether the Open in Orca button is enabled or disabled.
    let is_git_repo = path.join(".git").exists();

    // Get the folder's modification time
    let modified_time = fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .map(|time| {
            time.duration_since(SystemTime::UNIX_EPOCH)
                .map(|dur| dur.as_secs())
                .unwrap_or(0)
        })
        .unwrap_or(0);

    Some(ProjectItem {
        name,
        path: path.to_string_lossy().to_string(),
        has_workspace_file,
        is_git_repo,
        modified_time,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Scan the workspace folder at launch
    let initial_data = match scan_workspace_folders() {
        Ok(data) => {
            println!(
                "Successfully scanned workspace: {} projects",
                data.projects.len()
            );
            Some(data)
        }
        Err(e) => {
            eprintln!("Error scanning workspace: {}", e);
            None
        }
    };

    let builder = tauri::Builder::default();
    // Command+Q asks first (quit.rs): the default menu's Quit gives way to an item without the shortcut.
    // The default menu stays otherwise (its Edit items give the web views Cmd+C / Cmd+V and the like)
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(|app| {
            let menu = tauri::menu::Menu::default(app)?;
            match menu
                .items()?
                .first()
                .and_then(|item| item.as_submenu().cloned())
            {
                Some(app_menu) => quit::replace_menu_item(app, &app_menu)?,
                None => eprintln!(
                    "development-starter: the default menu has no app menu; its Quit quits without asking"
                ),
            }
            Ok(menu)
        })
        .on_menu_event(|app, event| {
            if event.id().as_ref() == quit::MENU_ID {
                app.exit(0);
            }
        });
    builder
        .on_page_load(move |webview, payload| {
            if webview.label() == "main" && payload.event() == PageLoadEvent::Finished {
                show_main_window_initially(webview.app_handle());
            }
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // When a new instance is launched, focus the existing main window.
            // This callback is called on a thread of the async runtime, so move to the main thread
            on_main_thread(app, show_main_window);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // Only one hotkey is registered, so which one was pressed is not checked
                    if event.state() == ShortcutState::Pressed {
                        on_main_thread(app, toggle_main_window);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // Set the application state
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            app.manage(AppState {
                data: Mutex::new(initial_data.clone()),
                last_scan_time: Mutex::new(if initial_data.is_some() { Some(SystemTime::now()) } else { None }),
                scan_mutex: Mutex::new(()),
                settings: Mutex::new(Settings::load(&settings_path)),
                settings_path,
                hotkey: Mutex::new(HotkeyState::default()),
                is_panel: AtomicBool::new(false),
                showing: Mutex::new(Showing::default()),
            });

            #[cfg(target_os = "macos")]
            {
                // Keep it out of the Dock and the app switcher. The bundle is so from launch
                // through LSUIElement in Info.plist, but a dev run has no Info.plist
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                if let Some(window) = app.get_webview_window("main") {
                    // SAFETY: setup runs on the main thread, and the window was just created and is
                    // alive
                    let converted = unsafe { panel::convert(window.ns_window()?) };
                    app.state::<AppState>()
                        .is_panel
                        .store(converted, Ordering::SeqCst);
                }
                quit::watch_command_q(app.handle());
            }
            // This app stays in the notification area, so it is not shown in the taskbar. A window
            // not in the taskbar cannot be brought back once it goes behind other windows, so it is
            // always shown on top (it hides when it loses the focus)
            #[cfg(not(target_os = "macos"))]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_skip_taskbar(true);
                let _ = window.set_always_on_top(true);
            }
            build_tray(app.handle())?;
            apply_hotkey(app.handle());

            // Handle the main window's events
            let app_handle = app.handle().clone();
            if let Some(window) = app.get_webview_window("main") {
                let main_window = window.clone();
                window.on_window_event(move |event| match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        // Cancel the close and hide it
                        api.prevent_close();
                        hide_main_window(&app_handle);
                    }
                    tauri::WindowEvent::Focused(false) => {
                        // Stop the key-input watcher. Otherwise it would take key input back from
                        // the app the user moved to.
                        // This notification can arrive late, so if the window was shown again in
                        // the meantime, do not stop it.
                        // Whether to hide is decided by the frontend (it does not hide while an
                        // action is running)
                        if !main_window.is_focused().unwrap_or(false) {
                            app_handle.state::<AppState>().showing.lock().unwrap().end();
                        }
                    }
                    _ => {}
                });
            }

            // Even if the page load does not complete, do not leave the window unshown.
            // Do it on the main thread so that the user's show and hide operations do not get in
            // between checking the flag and showing
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(5));
                on_main_thread(&app_handle, show_main_window_initially);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_projects,
            open_vscode,
            open_astragal,
            open_dagscape,
            open_beckwell,
            open_claude_desktop,
            open_codex,
            open_orca,
            open_github,
            open_github_prs,
            get_open_vscode_project_paths,
            get_settings,
            set_show_window_on_launch,
            set_launch_at_login,
            set_hotkey,
            get_user_config,
            set_default_action,
            set_action_in_menu,
            hide_window,
            about::about_info,
            notices::third_party_notices
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            #[cfg(not(target_os = "macos"))]
            let _ = app_handle;
            match event {
                tauri::RunEvent::WindowEvent { label: _, event: _, .. } => {
                    // Handle window events
                }
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { has_visible_windows: _, .. } => {
                    // When opened again from the Finder or `open -a` while running
                    show_main_window(app_handle);
                }
                _ => {}
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_command_takes_the_first_candidate_that_exists() {
        // Arrange
        let existing = std::env::current_exe().unwrap();
        let existing = existing.to_str().unwrap();
        let missing = std::env::temp_dir().join("development-starter-no-such-command");

        // Act
        let found = find_command(&[missing.to_str().unwrap(), existing], "fallback");

        // Assert
        assert_eq!(found, existing);
    }

    #[test]
    fn find_command_falls_back_when_no_candidate_exists() {
        // Arrange
        let missing = std::env::temp_dir().join("development-starter-no-such-command");

        // Act
        let found = find_command(&[missing.to_str().unwrap()], "fallback");

        // Assert
        assert_eq!(found, "fallback");
    }

    #[test]
    fn find_command_ignores_a_candidate_that_is_not_an_absolute_path() {
        // Arrange: a candidate that exists as a path relative to the current directory
        let directory = std::env::current_dir().unwrap();
        let relative = std::fs::read_dir(&directory)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .next()
            .unwrap();

        // Act
        let found = find_command(&[&relative], "fallback");

        // Assert
        assert_eq!(found, "fallback");
    }

    // On Windows a path starting with `/` points at the root of the drive. Even if it exists, it is
    // not chosen
    #[cfg(windows)]
    #[test]
    fn find_command_ignores_a_unix_style_path_that_resolves_to_the_drive_root() {
        // Arrange: a path with the drive name dropped from the current directory (`/a/b`). It
        // exists on the current drive
        let directory = std::env::current_dir().unwrap();
        let drive_relative: String = directory
            .components()
            .filter_map(|component| match component {
                std::path::Component::Normal(name) => Some(format!("/{}", name.to_string_lossy())),
                _ => None,
            })
            .collect();
        assert!(std::path::Path::new(&drive_relative).exists());

        // Act
        let found = find_command(&[&drive_relative], "fallback");

        // Assert
        assert_eq!(found, "fallback");
    }

    #[test]
    fn encode_query_value_keeps_slashes_and_escapes_url_delimiters() {
        // Arrange
        let path = "/Users/me/my project&x=1#top/日本";

        // Act
        let encoded = encode_query_value(path);

        // Assert
        assert_eq!(
            encoded,
            "/Users/me/my%20project%26x%3D1%23top/%E6%97%A5%E6%9C%AC"
        );
    }

    #[test]
    fn latest_connected_terminal_picks_the_connected_one_with_the_latest_output() {
        // Arrange
        let terminals = serde_json::json!([
            {"handle": "recent", "connected": true, "lastOutputAt": 200},
            {"handle": "closed", "connected": false, "lastOutputAt": 300},
            {"handle": "old", "connected": true, "lastOutputAt": 100}
        ]);
        // Act
        let handle = latest_connected_terminal(&terminals);
        // Assert
        assert_eq!(handle.as_deref(), Some("recent"));
    }

    #[test]
    fn latest_connected_terminal_is_none_without_a_connected_terminal() {
        // Arrange
        let terminals = serde_json::json!([{"handle": "closed", "connected": false}]);
        // Act
        let handle = latest_connected_terminal(&terminals);
        // Assert
        assert_eq!(handle, None);
    }
}
