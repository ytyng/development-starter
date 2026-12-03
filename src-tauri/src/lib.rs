use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tauri::webview::PageLoadEvent;
use tauri::{Manager, Runtime, State};

mod config;
mod placement;
use config::DirectoryConfig;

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
// 先に single-instance / dock Reopen で表示された後は、自動表示で閉じたウインドウを出し直さない。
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

#[cfg(not(target_os = "macos"))]
fn move_to_cursor_monitor<R: Runtime>(_window: &tauri::WebviewWindow<R>) {}

fn show_main_window<R: Runtime, M: Manager<R>>(manager: &M) {
    if let Some(window) = manager.get_webview_window("main") {
        move_to_cursor_monitor(&window);
        let _ = window.unminimize();
        if window.show().is_ok() {
            MAIN_WINDOW_SHOWN.store(true, Ordering::SeqCst);
        }
        let _ = window.set_focus();
    }
}

fn show_main_window_initially<R: Runtime, M: Manager<R>>(manager: &M) {
    if !MAIN_WINDOW_SHOWN.load(Ordering::SeqCst) {
        show_main_window(manager);
    }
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
    "/opt/homebrew/bin/code-insiders".to_string()
}

fn get_git_remote_info(project_path: &str) -> Result<(String, String), String> {
    // git remote get-url origin を実行
    let output = Command::new("git")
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
                    return std::process::Command::new(&vscode_cmd)
                        .arg(path.to_string_lossy().as_ref())
                        .spawn()
                        .map(|_| format!("VSCode ({}) opened with workspace file", vscode_cmd))
                        .map_err(|e| format!("Failed to launch VSCode: {}", e));
                }
            }
        }
    }

    // workspace file が見つからない場合やhas_workspace_fileがfalseの場合はフォルダを開く
    std::process::Command::new(&vscode_cmd)
        .arg(&project_path)
        .spawn()
        .map(|_| format!("VSCode ({}) opened with folder", vscode_cmd))
        .map_err(|e| format!("Failed to launch VSCode: {}", e))
}

// 候補パスのうち最初に存在するものを返し、どれも無ければ fallback を返す。
// GUI から起動された bundle アプリはシェルの PATH を継承しないため、
// CLI はフルパスで指定する必要がある。
fn find_command(candidates: &[&str], fallback: &str) -> String {
    for candidate in candidates {
        if std::path::Path::new(candidate).exists() {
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

fn open_url_scheme(url: &str) -> Result<(), String> {
    Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open {}: {}", url, e))
}

#[tauri::command]
fn open_astragal(project_path: String) -> Result<String, String> {
    println!("Opening Astragal for project: {}", project_path);
    // `astragal` コマンドは PATH へのインストールが任意 (メニューから入れる) なので、
    // 未インストールでも動くようにアプリ本体のバイナリにフォールバックする。
    // 起動済みなら single-instance 経由で既存ウインドウに新しいタブが開く。
    let astragal = find_command(
        &[
            "/usr/local/bin/astragal",
            "/Applications/Astragal.app/Contents/MacOS/astragal",
        ],
        "astragal",
    );
    Command::new(&astragal)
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
        let cli = "/usr/local/bin/dagscape";
        let output = if std::path::Path::new(cli).exists() {
            // `--` を挟み、`-` で始まるディレクトリ名をオプションと解釈させない
            Command::new(cli).arg("--").arg(&project_path).output()
        } else {
            Command::new("/usr/bin/open")
                .args(["-n", "-a", "Dagscape", "--args"])
                .arg(&project_path)
                .output()
        }
        .map_err(|e| format!("Failed to launch Dagscape: {}", e))?;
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
    let beckwell = find_command(&["/usr/local/bin/beckwell"], "beckwell");
    // ディレクトリ引数を渡すと、そのディレクトリを cwd にした新しいチャットタブが開く
    Command::new(&beckwell)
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
    open_url_scheme(&url)?;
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
    open_url_scheme(&url)?;
    Ok("Codex opened".to_string())
}

fn get_orca_command() -> String {
    find_command(&["/usr/local/bin/orca", "/opt/homebrew/bin/orca"], "orca")
}

// Orca の UI でプロジェクトのワークツリーをアクティブにする。
// Orca CLI にはワークツリーを直接選択するコマンドが無いが、`terminal switch` は
// そのターミナルが属するワークツリーへ UI を遷移させる (応答の navigated: true)。
// 生きているターミナルが無いワークツリーでは、`terminal create --focus` で
// ターミナルを作って遷移させる。
fn activate_orca_worktree(orca: &str, project_path: &str) -> Result<(), String> {
    let selector = format!("path:{}", project_path);
    let output = Command::new(orca)
        .args(["terminal", "list", "--worktree", &selector, "--json"])
        .output()
        .map_err(|e| format!("Failed to run orca terminal list: {}", e))?;
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid JSON from orca terminal list: {}", e))?;
    if json["ok"].as_bool() != Some(true) {
        return Err(format!("orca terminal list failed: {}", json["error"]));
    }
    // 最後に出力があったターミナル = 直近に使っていたものを前面に出す
    let handle = json["result"]["terminals"]
        .as_array()
        .and_then(|terminals| {
            terminals
                .iter()
                .filter(|t| t["connected"].as_bool() == Some(true))
                .max_by_key(|t| t["lastOutputAt"].as_u64().unwrap_or(0))
        })
        .and_then(|t| t["handle"].as_str())
        .map(|s| s.to_string());
    let Some(handle) = handle else {
        let output = Command::new(orca)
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
    let output = Command::new(orca)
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
fn move_orca_project_to_top(orca: &str, project_path: &str) -> Result<(), String> {
    let home_dir = std::env::var("HOME").unwrap_or_default();
    let script = PathBuf::from(home_dir).join("home-files/bin/orca-recently");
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

// Orca にこのパスのリポジトリが登録済みかを確認する。
// `orca repo list --json` の出力に `"<project_path>"` (前後にダブルクオート付き) が
// 含まれるかで判定する。JSON の path 値はダブルクオートで囲まれるため、閉じクオートまで
// 一致させることで前方一致による誤検出 (例: /foo/bar と /foo/bar-2) を避けられる。
fn is_orca_repo_registered(project_path: &str) -> bool {
    let output = match Command::new(get_orca_command())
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

// Orca でプロジェクトを開く。
// Orca には「特定リポジトリのウインドウを開く」CLI コマンドが無いため、
// (1) Orca アプリを起動してランタイムを待ち、(2) 未登録なら repo add で登録し、
// (3) ワークツリーをアクティブにして Recent 順の先頭に移動し、(4) Orca を前面に出す、
// という流れで対応する。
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

        // Orca を起動し、ランタイムが応答するまで待つ (起動済みなら即座に返る)。
        // repo list / repo add はランタイム起動中でないと実行できないため、
        // 必ず先に orca open を実行する。失敗すると後続の repo add も失敗し、
        // 根本原因が分かりにくくなるため、ここで終了ステータスを確認して早期リターンする。
        let open_output = Command::new(&orca)
            .arg("open")
            .output()
            .map_err(|e| format!("Failed to launch Orca: {}", e))?;
        if !open_output.status.success() {
            return Err(format!(
                "orca open failed: {}",
                String::from_utf8_lossy(&open_output.stderr)
            ));
        }

        // 未登録なら登録する (repo add は冪等だが、無駄な変更を避けるため確認してから実行)。
        let registered = is_orca_repo_registered(&project_path);
        if !registered {
            let output = Command::new(&orca)
                .args(["repo", "add", "--path", &project_path, "--json"])
                .output()
                .map_err(|e| format!("Failed to register repo to Orca: {}", e))?;
            if !output.status.success() {
                return Err(format!(
                    "orca repo add failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                ));
            }
        }

        // 前面化と並び替えは補助的な処理なので、失敗しても Orca の起動自体は成功扱いにする。
        if let Err(e) = activate_orca_worktree(&orca, &project_path) {
            eprintln!("{}", e);
        }
        if let Err(e) = move_orca_project_to_top(&orca, &project_path) {
            eprintln!("{}", e);
        }

        // Orca を前面に表示する (既に起動済みでバックグラウンドの場合に前面化するため)。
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

            std::process::Command::new("open")
                .arg(&github_url)
                .spawn()
                .map(|_| format!("Opened GitHub page: {}", github_url))
                .map_err(|e| format!("Failed to open GitHub: {}", e))
        }
        Err(e) => {
            // git remote が取得できない場合は、パスからプロジェクト名を取得してフォールバック
            let project_name = std::path::Path::new(&project_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown");

            println!("Failed to get git remote info: {}, using fallback", e);
            let fallback_url = format!("https://github.com/ytyng/{}", project_name);

            std::process::Command::new("open")
                .arg(&fallback_url)
                .spawn()
                .map(|_| format!("Opened GitHub page (fallback): {}", fallback_url))
                .map_err(|e| format!("Failed to open GitHub: {}", e))
        }
    }
}

#[tauri::command]
fn open_github_prs(project_path: String) -> Result<String, String> {
    println!("Opening GitHub PRs for project: {}", project_path);

    match get_git_remote_info(&project_path) {
        Ok((owner, repo)) => {
            let github_url = format!("https://github.com/{}/{}/pulls", owner, repo);

            std::process::Command::new("open")
                .arg(&github_url)
                .spawn()
                .map(|_| format!("Opened GitHub PRs: {}", github_url))
                .map_err(|e| format!("Failed to open GitHub PRs: {}", e))
        }
        Err(e) => {
            // git remote が取得できない場合は、パスからプロジェクト名を取得してフォールバック
            let project_name = std::path::Path::new(&project_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("unknown");

            println!("Failed to get git remote info: {}, using fallback", e);
            let fallback_url = format!("https://github.com/ytyng/{}/pulls", project_name);

            std::process::Command::new("open")
                .arg(&fallback_url)
                .spawn()
                .map(|_| format!("Opened GitHub PRs (fallback): {}", fallback_url))
                .map_err(|e| format!("Failed to open GitHub PRs: {}", e))
        }
    }
}

// VSCode で現在開いているプロジェクトのルートパス集合を取得する。
// lsof で VSCode プロセス群の cwd と開いている .code-workspace ファイルを調べ、
// スキャン対象ディレクトリ配下のプロジェクトルートにマッピングする。
// ps はワークスペースパスを引数に持たず、AppleScript はアクセシビリティ権限が
// 必要で不安定なため、lsof を採用している。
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

    tauri::Builder::default()
        .on_page_load(move |webview, payload| {
            if webview.label() == "main" && payload.event() == PageLoadEvent::Finished {
                show_main_window_initially(webview);
            }
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // 新しいインスタンスが起動した時に既存のメインウィンドウにフォーカスを当てる。
            // このコールバックは非同期ランタイムのスレッドで呼ばれるので、メインスレッドに移す
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || show_main_window(&handle));
        }))
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // アプリケーションステートを設定
            app.manage(AppState {
                data: Mutex::new(initial_data.clone()),
                last_scan_time: Mutex::new(if initial_data.is_some() { Some(SystemTime::now()) } else { None }),
                scan_mutex: Mutex::new(()),
            });

            // メインウインドウのクローズイベントをハンドル
            let app_handle = app.handle().clone();
            if let Some(window) = app.get_webview_window("main") {
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        // クローズをキャンセル
                        api.prevent_close();
                        
                        // アプリケーションを隠す
                        let _ = app_handle.hide();
                    }
                });
            }

            // ページ読み込みが完了しない場合でも、ウインドウが出ないままにはしない。
            // フラグの確認と表示の間にユーザーの表示・非表示操作が割り込まないよう、メインスレッドで行う
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(5));
                let handle = app_handle.clone();
                let _ = app_handle.run_on_main_thread(move || show_main_window_initially(&handle));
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
            get_open_vscode_project_paths
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            match event {
                tauri::RunEvent::WindowEvent { label: _, event: _, .. } => {
                    // ウィンドウイベント処理
                }
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { has_visible_windows: _, .. } => {
                    // macOS の dock アイコンクリック時の処理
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
}
