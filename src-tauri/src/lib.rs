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
use config::DirectoryConfig;
use settings::Settings;
use showing::Showing;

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
    pub scan_mutex: Mutex<()>, // スキャン処理の排他制御用
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub hotkey: Mutex<HotkeyState>,
    // メインウインドウをパネルにできたか。できなかった時は通常のウインドウとして表示・非表示する
    pub is_panel: AtomicBool,
    pub showing: Mutex<Showing>,
}

#[derive(Default)]
pub struct HotkeyState {
    // OS に登録できているホットキー
    registered: Option<Shortcut>,
    // 設定のホットキーを登録できなかった理由
    problem: Option<String>,
}

// 30秒経過チェック関数
fn is_scan_needed(last_scan_time: &Mutex<Option<SystemTime>>) -> bool {
    let last_time = last_scan_time.lock().unwrap();
    match *last_time {
        Some(time) => {
            match time.elapsed() {
                Ok(elapsed) => elapsed >= Duration::from_secs(30),
                Err(_) => true, // 時間取得エラーの場合はスキャンが必要と判断
            }
        }
        None => true, // 初回実行時はスキャンが必要
    }
}

// バックグラウンドでのスキャン更新を実行する関数
// 起動直後の白い画面を見せないため、メインウインドウは非表示で作り、初回のページ読み込み完了後に表示する。
// 先に single-instance / Reopen / ホットキー / トレイで表示された後は、自動表示で閉じたウインドウを出し直さない。
static MAIN_WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

// マウスカーソルのあるモニターへウインドウを移す。
// モニターとカーソルは Tauri の API ではなく AppKit から point で読む。Tauri の API はモニターごとに違う scale を
// 掛けた値を返すうえ、tauri-runtime-wry 2.10 以前の macOS の work_area は y がメニューバーの分ずれている。
// 移動も NSWindow を直接操作する。Tauri の set_position はメインキューに非同期で積まれるため、直後の show が先に
// 効き、元の位置で一瞬表示されてしまう。最小化の解除も元の位置から始まるので、unminimize より先に呼ぶこと。
// AppKit はメインスレッド専用なので、メインスレッドから呼ぶこと (それ以外では何もしない)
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
    // SAFETY: 引数を取らず NSPoint を返すだけのクラスメソッド
    let mouse = unsafe { NSEvent::mouseLocation() };
    let cursor = (mouse.x, primary_height - mouse.y);
    let Ok(ns_window) = window.ns_window() else {
        return;
    };
    // SAFETY: Tauri が返す NSWindow のポインタは autorelease 済みで、現在の autorelease pool の間は有効。
    // メインスレッドで、この関数の中だけで使い終える
    let ns_window: &NSWindow = unsafe { &*ns_window.cast() };
    // ネイティブのフルスクリーンはその画面の Space に属しているので、位置を変えても他の画面へは移らない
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

// Windows の仮想スクリーンは全モニターで 1 つの物理ピクセルの座標系なので、Tauri の API の値をそのまま使える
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

// コンソールを持たない GUI アプリからコンソールプログラム (git など) を呼ぶと、Windows は呼ぶたびに
// コンソールウインドウを出す。CREATE_NO_WINDOW で出さない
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

// メインウインドウを表示して、キー入力を受け取る。AppKit を使うので、メインスレッドから呼ぶこと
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
        // SAFETY: このウインドウは起動時にパネルにしてあり、アプリの終了まで閉じない。ここはメインスレッド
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

// 表示 `id` が続く間、キー入力がページに届く状態を保つ。何をするかは showing::watch_step が決める。
// キーウインドウでも WebView が first responder でなければ、キー入力はすべて捨てられる。表示の直後に数回確かめる。
// その後は Siri の入力ウインドウを見張る。macOS 27 はいつでもこれをアプリ内に出し、出ている間はキー入力をすべて奪う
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
                // SAFETY: このウインドウは起動時にパネルにしてあり、アプリの終了まで閉じない。ここはメインスレッド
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
                    // SAFETY: 上と同じ
                    showing::WatchStep::HideSiriInputWindow => unsafe {
                        panel::hide_siri_input_windows()
                    },
                    // SAFETY: 上と同じ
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

// メインウインドウを隠す。キー入力は前のアプリへ戻る。メインスレッドから呼ぶこと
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
    // アプリごと隠すと設定ウインドウ等も隠れるので、開いている間はメインウインドウだけを消す
    let settings_open = is_app_window_open(app);
    if app.state::<AppState>().is_panel.load(Ordering::SeqCst) {
        if let Ok(ns_window) = window.ns_window() {
            // SAFETY: このウインドウは起動時にパネルにしてあり、アプリの終了まで閉じない。ここはメインスレッド
            unsafe { panel::hide(ns_window, !settings_open) };
            return;
        }
    }
    let _ = window.hide();
    // 通常のウインドウはアプリをアクティブにして表示しているので、ウインドウを消しただけでは
    // キー入力が前のアプリへ戻らない。アプリごと隠す
    if !settings_open {
        let _ = app.hide();
    }
}

#[cfg(not(target_os = "macos"))]
fn order_out(_app: &AppHandle, window: &tauri::WebviewWindow) {
    let _ = window.hide();
}

// ホットキーで呼ぶ。表示中でもキー入力を受け取っていなければ、隠さずに受け取り直す。メインスレッドから呼ぶこと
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

// 登録済みのホットキーを解除する。解除できたら true。
// 解除できなかった時は OS に登録が残っているので、登録済みのままにして状態をずらさない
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

// ホットキーを OS に登録する。先に release_hotkey で前のものを解除しておくこと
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

// 設定のホットキーを OS に登録する。登録済みのものが設定と違えば解除する。
// 登録・解除はメインスレッドで処理されて完了を待つので、ロックを持ったまま呼ばない。
// プラグインは自分のロックを持ったままホットキーのハンドラーを呼び、登録・解除でも同じロックを取るので、
// ハンドラーから呼ばれる処理 (toggle_main_window とその先) の中からは呼ばないこと。固まる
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
    let show = MenuItem::with_id(app, "show", "Show development-starter", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings\u{2026}", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit development-starter", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &about,
            &licenses,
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
            "quit" => app.exit(0),
            _ => {}
        });
    // テンプレート画像にして、メニューバーの明暗に色を合わせる
    #[cfg(target_os = "macos")]
    let tray = tray
        .icon(tauri::include_image!("icons/tray-template.png"))
        .icon_as_template(true);
    // Windows にテンプレート画像の仕組みは無く、黒一色の画像は暗いタスクバーで見えないので、アプリのアイコンを出す。
    // 左クリックはウインドウの表示にして、メニューは右クリックで出す (Windows のトレイの慣習)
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
    height: 400.0,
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

// 設定ウインドウ等を表示する。通常のウインドウで、最初に開く時に作り、閉じる時は隠して次に使い回す
// (開くたびに作って破棄すると、閉じたウインドウの実体が残り続けた)。メインスレッドから呼ぶこと
fn show_app_window(app: &AppHandle, spec: &AppWindow) {
    // メインウインドウは他のウインドウより手前に出るので、出したままだと設定ウインドウに被さる
    hide_main_window(app);
    let window = match app.get_webview_window(spec.label) {
        Some(window) => {
            // 前に開いた時のページが残っているので、今の設定を読み直させる (`settings-shown` 等)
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
    // 通常のウインドウなので、アプリをアクティブにして前面に出す。開いている間も Dock には出さない。
    // 開いている間だけ Dock に出す (ActivationPolicy を切り替える) と、閉じた後も Dock の「最近使ったアプリ」に残ることがある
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
    // ページが描かれるまでの白い画面を見せない (メインウインドウの backgroundColor と同じ色)
    .background_color(tauri::window::Color(0x10, 0x18, 0x28, 0xff))
    .build()?;
    let app_handle = app.clone();
    let this_window = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            // この後アプリごと隠すので、メインウインドウが出ていたら先に隠して、表示中の状態を残さない
            hide_main_window(&app_handle);
            let _ = this_window.hide();
            // アプリがアクティブなままウインドウが無くなると、キー入力がどこにも届かない。アプリごと隠して前のアプリへ返す。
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

// 設定ウインドウに渡す今の設定
#[derive(Debug, Serialize)]
struct SettingsView {
    // 今のホットキー。設定が無い時と、設定を読めない時 (理由は hotkey_problem) は None
    hotkey: Option<HotkeyView>,
    hotkey_problem: Option<String>,
    show_window_on_launch: bool,
    launch_at_login: bool,
}

#[derive(Debug, Serialize)]
struct HotkeyView {
    // 表示用の表記 (`Ctrl+Option+Space`)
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

// 設定を変えて保存する。保存できなかった時は、動いている設定も変えない。
// 設定のコマンドは同期コマンド (メインスレッド) のままにしている。保存するのは小さいローカルファイルで、
// 別スレッドへ逃がすと、メインスレッドで読み書きしているホットキーの登録状態と競合する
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

// ホットキーを変える。`combination` が None なら解除する。
// 新しいホットキーは保存する前に登録し、OS に断られた組み合わせを保存しない。
// 登録か保存に失敗した時は、設定に残っている前のホットキーへ戻す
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

// フロントエンドからウインドウを隠す。
// フォーカスを失った通知は遅れて届くことがあり、その間に出し直されたウインドウを隠さないよう、
// `only_if_unfocused` の時は今フォーカスが無いことを確かめる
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
            // 排他制御でスキャンの重複実行を防ぐ
            if let Ok(_guard) = state.scan_mutex.try_lock() {
                println!("Starting background scan...");

                match scan_workspace_folders() {
                    Ok(new_data) => {
                        // データを更新
                        if let Ok(mut data) = state.data.lock() {
                            *data = Some(new_data);
                            println!("Background scan completed successfully");
                        }

                        // スキャン時間を更新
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

    // 30秒経過チェック、経過していればバックグラウンドスキャンを開始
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
    // code-insiders が利用可能かチェック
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
    // bin\code.cmd はバッチファイルで、引数の受け渡しに cmd.exe の解釈が挟まる。本体の exe を直接呼ぶ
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

// アプリのインストーラー (NSIS、ユーザー単位) が入れる場所 `%LOCALAPPDATA%\<アプリ名>\<exe>`
#[cfg(windows)]
fn local_app_exe(app: &str, exe: &str) -> String {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    format!("{local}\\{app}\\{exe}")
}

fn get_git_remote_info(project_path: &str) -> Result<(String, String), String> {
    // git remote get-url origin を実行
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

    // GitHub URL をパース
    // SSH形式: git@github.com:owner/repo.git
    // HTTPS形式: https://github.com/owner/repo.git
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
        // .code-workspace ファイルを探す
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

    // workspace file が見つからない場合やhas_workspace_fileがfalseの場合はフォルダを開く
    command(&vscode_cmd)
        .arg(&project_path)
        .spawn()
        .map(|_| format!("VSCode ({}) opened with folder", vscode_cmd))
        .map_err(|e| format!("Failed to launch VSCode: {}", e))
}

// 候補パスのうち最初に存在するものを返し、どれも無ければ fallback を返す。
// GUI から起動された bundle アプリはシェルの PATH を継承しないため、
// CLI はフルパスで指定する必要がある。
// 絶対パスでない候補は使わない。Windows では `/usr/local/bin/x` がドライブ直下 (`C:\usr\local\bin\x`) を指し、
// そこは他のユーザーがファイルを置ける場所になりうる。
fn find_command(candidates: &[&str], fallback: &str) -> String {
    for candidate in candidates {
        let path = std::path::Path::new(candidate);
        if path.is_absolute() && path.exists() {
            return candidate.to_string();
        }
    }
    fallback.to_string()
}

// URL のクエリ値をパーセントエンコードする。
// パス区切りの '/' は claude:// / codex:// どちらも生のまま受け付けるので残す。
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

// URL を、そのスキームに登録されたアプリ (https なら既定のブラウザ) で開く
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
    // `astragal` コマンドは PATH へのインストールが任意 (メニューから入れる) なので、
    // 未インストールでも動くようにアプリ本体のバイナリにフォールバックする。
    // 起動済みなら single-instance 経由で既存ウインドウに新しいタブが開く。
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

// Dagscape の CLI は LaunchServices (`open -n`) で新しいプロセスを起動してすぐ終わるので、
// 終了ステータスを待って失敗を画面に返す。待つ間 UI を止めないよう spawn_blocking に逃がす。
#[tauri::command]
async fn open_dagscape(project_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        println!("Opening Dagscape for project: {}", project_path);
        if !std::path::Path::new(&project_path).join(".git").exists() {
            return Err(format!("Not a git repository: {}", project_path));
        }
        // `dagscape` コマンドは PATH へのインストールが任意 (メニューから入れる)。
        // 無い時に .app 内のバイナリを直接起動すると、Dagscape は `--` を解釈せず
        // パスを捨てるうえ、このアプリの子プロセスになるので、CLI と同じく open で起動する。
        #[cfg(not(windows))]
        let output = {
            let cli = "/usr/local/bin/dagscape";
            if std::path::Path::new(cli).exists() {
                // `--` を挟み、`-` で始まるディレクトリ名をオプションと解釈させない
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
    // ディレクトリ引数を渡すと、そのディレクトリを cwd にした新しいチャットタブが開く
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

// ChatGPT.app (bundle id: com.openai.codex) が codex:// スキームを持つ。
// `codex://threads/new?path=<絶対パス>` で、そのフォルダを作業先にした新しいスレッドが開く。
// 公開ドキュメントは無く、アプリ同梱の JS のディープリンク解析処理から確認した仕様。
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

// 最後に出力があったターミナル = 直近に使っていたものを選ぶ
fn latest_connected_terminal(terminals: &serde_json::Value) -> Option<String> {
    terminals
        .as_array()?
        .iter()
        .filter(|t| t["connected"].as_bool() == Some(true))
        .max_by_key(|t| t["lastOutputAt"].as_u64().unwrap_or(0))?["handle"]
        .as_str()
        .map(|s| s.to_string())
}

// Orca の UI でプロジェクトのワークツリーをアクティブにする。
// Orca CLI にはワークツリーを直接選択するコマンドが無いが、`terminal switch` は
// そのターミナルが属するワークツリーへ UI を遷移させる (応答の navigated: true)。
// 生きているターミナルが無いワークツリーでは、`terminal create --focus` で
// ターミナルを作って遷移させる。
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
    // UI が遷移できなくても ok: true で navigated: false を返すことがあるため、遷移結果を見る
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid JSON from orca terminal switch: {}", e))?;
    if json["result"]["focus"]["navigated"].as_bool() != Some(true) {
        return Err(format!("orca terminal switch did not navigate: {}", json));
    }
    Ok(())
}

// Orca のプロジェクト一覧 (Recent 順) で、このプロジェクトを一番上に移動する。
// orca-recently は内部で `orca` を呼ぶが、GUI 起動のアプリの PATH には orca が
// 無いことがあるため、ORCA_CLI_COMMAND でフルパスを渡す。
// また shebang が `/usr/bin/env python3` で、GUI の PATH (/usr/bin:/bin:...) だと
// macOS 同梱の Python 3.9 が選ばれ、`dict | None` の型注釈で TypeError になる。
// Homebrew の python3 が先に見つかるよう PATH の先頭に足す。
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

// orca-recently は shebang で動くスクリプトで、Windows はそのままでは実行できない
#[cfg(not(unix))]
fn move_orca_project_to_top(_orca: &str, _project_path: &str) -> Result<(), String> {
    Ok(())
}

// Orca にこのパスのリポジトリが登録済みかを確認する。
// `orca repo list --json` の出力に `"<project_path>"` (前後にダブルクオート付き) が
// 含まれるかで判定する。JSON の path 値はダブルクオートで囲まれるため、閉じクオートまで
// 一致させることで前方一致による誤検出 (例: /foo/bar と /foo/bar-2) を避けられる。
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

// Orca を起動し、ランタイムが応答するまで待つ (起動済みなら即座に返る)。
// 失敗すると後続の repo add も失敗して根本原因が分かりにくくなるので、終了ステータスを見て止める。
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

// CLI だけで、起動済みの Orca にプロジェクトを開かせる。戻り値は、元から登録済みだったか
fn open_orca_project_with_cli(orca: &str, project_path: &str) -> Result<bool, String> {
    // 未登録なら登録する (repo add は冪等だが、無駄な変更を避けるため確認してから実行)。
    let registered = is_orca_repo_registered(project_path);
    if !registered {
        add_orca_repo(orca, project_path)?;
    }
    // 前面化と並び替えは補助的な処理なので、失敗しても Orca の起動自体は成功扱いにする。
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

// open_orca_project_with_cli と同じことを RPC で行う。
// 途中の RPC が失敗したら、その段だけ CLI でやり直す (Orca の更新で RPC が変わった時のため)。
// ただし terminal.focus / create は送った後の失敗でやり直すと、ターミナルが二重にできうるのでやり直さない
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

// activate_orca_worktree の RPC 版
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
    // 形が変わった一覧を「ターミナルが無い」と読むと、開くたびにターミナルを作ってしまう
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

// move_orca_project_to_top (orca-recently) の RPC 版。
// Orca が知らない項目は黙って捨てられうるので、書いた値が読めるかまで確かめる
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

// macOS の Orca はウインドウを全部閉じても動き続け、RPC にも答える。その間に terminal.focus を送ると失敗し、
// 後の `open -a Orca` で開いたウインドウには前のワークツリーが出る。そこで `orca open` と同じく
// ウインドウが出ているかを見て、出ていなければ `orca open` に出させる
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

// 起動済みの Orca へは CLI を使わずソケットへ直接 RPC を送る (CLI は 1 回 0.6〜1.5 秒かかる)。
// 応答が無ければ Orca を起動してもう一度試し、それでも RPC が使えなければ CLI で行う。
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

// Orca でプロジェクトを開く。
// Orca には「特定リポジトリのウインドウを開く」CLI コマンドが無いため、
// (1) Orca が動いていなければ起動してランタイムを待ち、(2) 未登録なら登録し、
// (3) ワークツリーをアクティブにして Recent 順の先頭に移動し、(4) Orca を前面に出す、
// という流れで対応する (open_orca_project)。
// orca open や repo list/add は外部プロセス呼び出しでブロックしうるため、
// async コマンドにして spawn_blocking で専用スレッドに逃がす。
#[tauri::command]
async fn open_orca(project_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        println!("Opening Orca for project: {}", project_path);
        let orca = get_orca_command();

        // Orca は git リポジトリのみ扱えるため、.git が無いディレクトリは弾く。
        // フロントエンドでもボタンを非活性化しているが、コマンドは任意パスを
        // 受け取り得るため、バックエンドでも防御的に確認する。
        if !std::path::Path::new(&project_path).join(".git").exists() {
            return Err(format!("Not a git repository: {}", project_path));
        }

        let registered = open_orca_project(&orca, &project_path)?;

        // Orca を前面に表示する (既に起動済みでバックグラウンドの場合に前面化するため)。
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
            // git remote が取得できない場合は、パスからプロジェクト名を取得してフォールバック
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
            // git remote が取得できない場合は、パスからプロジェクト名を取得してフォールバック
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

// VSCode で現在開いているプロジェクトのルートパス集合を取得する。
// lsof で VSCode プロセス群の cwd と開いている .code-workspace ファイルを調べ、
// スキャン対象ディレクトリ配下のプロジェクトルートにマッピングする。
// ps はワークスペースパスを引数に持たず、AppleScript はアクセシビリティ権限が
// 必要で不安定なため、lsof を採用している。
#[cfg(unix)]
fn get_open_vscode_paths(scan_dirs: &[PathBuf]) -> HashSet<String> {
    let mut open_paths = HashSet::new();
    // 安定版 (Visual Studio Code.app) と Insiders 版 (Visual Studio Code - Insiders.app)
    // の両方にマッチさせて VSCode プロセスの PID を取得する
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
    // lsof の機械可読出力 (-F fn) で fd とファイル名を取得する。
    // 一部の PID が消えていても lsof は部分的に出力するので status は見ない。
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
    // scan_dir ごとに "<scan_dir>/" のプレフィックスを用意しておく
    let prefixes: Vec<String> = scan_dirs
        .iter()
        .map(|dir| format!("{}/", dir.to_string_lossy()))
        .collect();
    let mut current_fd = String::new();
    for line in text.lines() {
        if let Some(fd) = line.strip_prefix('f') {
            current_fd = fd.to_string();
        } else if let Some(name) = line.strip_prefix('n') {
            // cwd (フォルダで開いたウインドウ) か、開いている .code-workspace ファイル
            // (ワークスペースで開いたウインドウ) のみを対象にする
            let is_cwd = current_fd == "cwd";
            let is_workspace_file = name.ends_with(".code-workspace");
            if !is_cwd && !is_workspace_file {
                continue;
            }
            // scan_dir 配下なら最初のパス成分をプロジェクトルートとして登録する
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

// Windows には pgrep / lsof が無く、他のプロセスの cwd を読む手軽な手段も無いので、何も返さない
#[cfg(not(unix))]
fn get_open_vscode_paths(_scan_dirs: &[PathBuf]) -> HashSet<String> {
    HashSet::new()
}

// VSCode で開いているプロジェクトのルートパス一覧を返す Tauri コマンド。
// フロントエンドはプロジェクト一覧を描画した後に非同期で呼び出し、
// 結果が返ってきたら該当プロジェクトの文字色を変える。
// 同期コマンドはメインスレッドで実行され、pgrep/lsof の spawn 中に UI が固まる
// 可能性があるため、async コマンドにして spawn_blocking でブロッキング処理を
// 専用スレッドに逃がす。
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

    // workspace ディレクトリと home-files ディレクトリをスキャン対象として結合
    let scan_dirs = DirectoryConfig::get_all_scan_dirs();

    // ディレクトリ内のサブディレクトリをスキャン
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
                // ドットで始まるディレクトリを除外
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

    // 更新日時でソート（新しい順）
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

    // .code-workspace ファイルがあるかチェック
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

    // git リポジトリかどうかをチェックする。
    // 通常のリポジトリは .git ディレクトリ、worktree / submodule は .git ファイルなので、
    // 種別を問わず .git の存在で判定する。Orca は git リポジトリのみ扱えるため、
    // フロントエンドで Open in Orca ボタンの活性 / 非活性の判定に使う。
    let is_git_repo = path.join(".git").exists();

    // フォルダの更新日時を取得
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
    // 起動時に workspace フォルダをスキャン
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
        .plugin(tauri_plugin_dialog::init())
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
            // 新しいインスタンスが起動した時に既存のメインウィンドウにフォーカスを当てる。
            // このコールバックは非同期ランタイムのスレッドで呼ばれるので、メインスレッドに移す
            on_main_thread(app, show_main_window);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // 登録するホットキーは 1 つだけなので、どれが押されたかは見ない
                    if event.state() == ShortcutState::Pressed {
                        on_main_thread(app, toggle_main_window);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // アプリケーションステートを設定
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
                // Dock とアプリの切り替えに出さない。bundle は Info.plist の LSUIElement で起動時からそうなるが、
                // dev 実行には Info.plist が無い
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                if let Some(window) = app.get_webview_window("main") {
                    // SAFETY: setup はメインスレッドで動き、ウインドウは作られた直後で生きている
                    let converted = unsafe { panel::convert(window.ns_window()?) };
                    app.state::<AppState>()
                        .is_panel
                        .store(converted, Ordering::SeqCst);
                }
                quit::watch_command_q(app.handle());
            }
            // タスクトレイに常駐するアプリなので、タスクバーには出さない。タスクバーに無いウインドウは他のウインドウの
            // 後ろへ回ると戻せないので、常に手前に出す (フォーカスを失えば隠れる)
            #[cfg(not(target_os = "macos"))]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_skip_taskbar(true);
                let _ = window.set_always_on_top(true);
            }
            build_tray(app.handle())?;
            apply_hotkey(app.handle());

            // メインウインドウのイベントをハンドル
            let app_handle = app.handle().clone();
            if let Some(window) = app.get_webview_window("main") {
                let main_window = window.clone();
                window.on_window_event(move |event| match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        // クローズをキャンセルして隠す
                        api.prevent_close();
                        hide_main_window(&app_handle);
                    }
                    tauri::WindowEvent::Focused(false) => {
                        // キー入力の見張りを止める。止めないと、ユーザーが移った先のアプリからキー入力を奪い返す。
                        // この通知は遅れて届くことがあるので、その間に出し直されていたら止めない。
                        // 隠すかどうかはフロントエンドが決める (アクションの実行中は隠さない)
                        if !main_window.is_focused().unwrap_or(false) {
                            app_handle.state::<AppState>().showing.lock().unwrap().end();
                        }
                    }
                    _ => {}
                });
            }

            // ページ読み込みが完了しない場合でも、ウインドウが出ないままにはしない。
            // フラグの確認と表示の間にユーザーの表示・非表示操作が割り込まないよう、メインスレッドで行う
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
                    // ウィンドウイベント処理
                }
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { has_visible_windows: _, .. } => {
                    // 起動中に Finder や `open -a` でもう一度開かれた時の処理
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
        // Arrange: カレントディレクトリからの相対パスとして実在する候補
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

    // Windows では `/` で始まるパスがドライブ直下を指す。実在していても選ばない
    #[cfg(windows)]
    #[test]
    fn find_command_ignores_a_unix_style_path_that_resolves_to_the_drive_root() {
        // Arrange: カレントディレクトリからドライブ名を落としたパス (`/a/b`)。現在のドライブで実在する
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
