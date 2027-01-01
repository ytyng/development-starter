
# development-starter project details

## Overview

A Tauri launcher application for quickly opening the projects in ${HOME}/workspace. It can launch a development environment in VSCode or iTerm and open GitHub pages quickly with keyboard shortcuts.
It stays in the menu bar (tray) and does not appear in the Dock. The window can be shown by the hotkey, from the tray, or by launching the app again.
It runs on macOS and Windows (what differs on Windows is in the "Windows" section).

## Frameworks and tech stack

- **Tauri2**: desktop application framework
- **Svelte5**: frontend framework
- **Tailwind4**: CSS framework
- **Rust**: backend language

## Project structure

```
development-starter/
├── src/                    # Svelte frontend
│   ├── lib/
│   │   ├── actions.ts     # The list of actions and which one is the default action
│   │   └── ActionIcon.svelte # Icons of the actions
│   ├── routes/
│   │   ├── +page.svelte   # Main page
│   │   ├── settings/+page.svelte # Settings window
│   │   ├── about/+page.svelte # About window (version and build time)
│   │   └── licenses/+page.svelte # Third-Party Licenses window
│   └── app.html
├── src-tauri/              # Tauri backend
│   ├── src/
│   │   ├── lib.rs         # Main logic
│   │   ├── about.rs       # About: version, build time, time zone abbreviation
│   │   ├── notices.rs     # Third-Party Licenses (embedded LICENSE + THIRD-PARTY-NOTICES.txt)
│   │   ├── quit.rs        # Command+Q asks before quitting (macOS)
│   │   ├── update.rs      # Check for Updates… (tauri-plugin-updater, all in Rust)
│   │   ├── orca_rpc.rs    # RPC to the socket of Orca's runtime (macOS)
│   │   ├── panel.rs       # Makes the main window an NSPanel (macOS)
│   │   ├── showing.rs     # Decisions of the key-input watcher while shown
│   │   ├── settings.rs    # Reading and writing the settings file (settings.json)
│   │   ├── user_config.rs # Reading and writing the config shared between machines (config.toml)
│   │   ├── files.rs       # Replacing a file safely
│   │   ├── hotkey.rs      # Reading and writing hotkey strings
│   │   ├── placement.rs   # Computing where to place the window
│   │   └── main.rs        # Entry point
│   ├── Info.plist         # LSUIElement (not shown in the Dock)
│   ├── tauri.release.conf.json # createUpdaterArtifacts, passed with --config by the release workflow only
│   └── Cargo.toml         # Rust dependencies
├── tests/                  # Test scripts
└── build/                  # Build output
```

## Main features

### Icon creation info

The app icon was made with the icon-creator MCP:

```
pictogram: "code"
background_color: "#4a6b5a" (a color between green and blue)
pictogram_color: "#ffffff" (white)
size: 1024
margin_percent: 10
```

The macOS `icon.icns` / `Assets.car` / `IconInfo.plist` are made with `macos-icon.swift` from the app-icon-sizing skill
(needs Xcode and `rsvg-convert`). Do not use the `icon.icns` from `iconutil` or `tauri icon`. Without `Assets.car` in the bundle,
the icon shows shrunk inside a light plate in the small lists of macOS 27 (System Settings and so on).

- `src-tauri/icons/source/mac-large.png`: the 1024x1024 base image made with the settings above
- `src-tauri/icons/source/app-icon-small.svg`: for 16pt / 32pt (@1x). The background extends to the edges and the pictogram is larger

```bash
ICON_SKILL=~/.claude/skills/app-icon-sizing scripts/build-macos-icon.sh
```

The Windows `src-tauri/icons/icon.ico` (exe, taskbar, notification area) is made with `margin_percent: 0`.
Windows does not add padding, so with a margin the icon looks small.

```bash
URL=$(ytyng-media-cli get_icon_creator_url --pictogram=code --background-color="#4a6b5a" --pictogram-color="#ffffff" --size=1024 --margin-percent=0 | tail -1)
curl -fsSL "$URL" -o /tmp/development-starter-icon-windows.png
npx tauri icon /tmp/development-starter-icon-windows.png -o /tmp/development-starter-icons-windows
cp /tmp/development-starter-icons-windows/icon.ico src-tauri/icons/
```

The tray icon is made from `src-tauri/icons/tray-template.svg` (the same `< >` as the app icon). It is a template image of black and transparency only.

```bash
rsvg-convert -w 44 -h 44 src-tauri/icons/tray-template.svg -o src-tauri/icons/tray-template.png
```

### Main features

- **Project search**: narrow down projects quickly with incremental search
- **Launching applications**: launch Orca / VSCode / Beckwell / Claude Desktop / ChatGPT (Codex) / Astragal / Dagscape on the selected project
- **GitHub integration**: open the project's GitHub page and PR page
- **Keyboard operation**: every feature can be run with a keyboard shortcut
- **Stays resident**: stays in the menu bar (tray). The tray menu is About development-starter / Third-Party Licenses / Check for Updates… / Show / Settings… / Quit
- **Hotkey**: show and hide the window from any app (the default is `Ctrl+Option+Space`)
- **Settings**: the hotkey / whether to show the window on launch / whether to launch at login / which actions are in the ⋯ menu
- **Default action**: the action that Enter and a row click run can be changed for each project

#### Keyboard shortcuts

- `↑↓` / `Ctrl+N` `Ctrl+P`: move the project selection
- `Enter`: the default action (without a setting, Orca, or VSCode if it is not a git repository). The bottom of the screen shows what it runs for the selected project
- `Shift+Enter`: open in VSCode
- `Option+Enter`: open in Beckwell
- `Ctrl+O`: Orca / `Ctrl+V`: VSCode / `Ctrl+B`: Beckwell / `Ctrl+A`: Astragal / `Ctrl+D`: Dagscape
- `Ctrl+C`: Claude Desktop / `Ctrl+G`: ChatGPT (Codex)
- `Ctrl+H`: GitHub page / `Ctrl+R`: GitHub Pull Requests page
- `Esc`: hide the window (if the ⋯ menu is open, only close the menu)

#### Behavior when an action runs

An action on a project (launching an app, a GitHub page, copying the path) goes through `runAction` whether it is run from the keyboard, a row click or the buttons at the bottom right of the row, and behaves the same.

- While it runs, the target row is dimmed with a spinner, and no other action is accepted
- On success, the window is hidden and the search is cleared
- On failure, the window is not hidden, the row's display is restored right away, and the reason for the failure is shown in a snackbar at the bottom of the screen for 8 seconds
- If it has not finished after 10 seconds, the row's display is restored and other actions are accepted (the work continues, and if it succeeds later the window is hidden)
- An action that took more than 10 seconds does nothing on screen when it completes if another action has started since
- If the window is hidden while it runs (Esc / hotkey), that action also does nothing on screen when it completes (so as not to hide a window shown again, or show a failure from the previous showing)

#### The ⋯ menu and the default action

The ⋯ button at the right end of a row's buttons opens a menu with the actions that the settings put into it, and `Default action...`.

- `Default action...` switches to the list of default actions for that project. `Reset to default` removes the setting. Copying the path cannot be chosen
- A project whose default action differs from the built-in one (`changedDefaultAction`) has a badge with its name to the right of the Editing badge, and the button of that action (the ⋯ button if the action is in the ⋯ menu) has a different background color. Writing the built-in one into `config.toml` does not count as changed
- While the menu is open, the list and the shortcuts do not react. `↑↓` / `Tab` move between the items and Enter chooses. A click outside the menu only closes it
- The Ctrl shortcuts of the actions in the ⋯ menu keep working

#### Showing and hiding the window

- Ways to show it: the hotkey / Show in the tray / launching the app again (whether by running the binary directly or by `open -a`)
- The hotkey toggles between shown and hidden. If the window is shown but is not receiving key input, it takes key input again instead of hiding
- It hides when it loses the focus. But it does not hide while an action is running or while the failure snackbar is shown; if it has no focus when that ends, it hides
- When hidden, the search and the snackbar are cleared

#### Settings

Settings is a separate normal window, opened from Settings… in the tray menu. The checkbox items are applied and saved immediately, and the hotkey when Apply is pressed.

| Item | Default | Description |
|---|---|---|
| Hotkey | `Ctrl+Option+Space` | The hotkey that shows and hides the window. Choose the modifier keys with checkboxes and the key from a list, and apply with Apply. Choosing No hotkey for the key removes it |
| Show the main window on launch | ON | If OFF, launching does not show the window and the app appears only in the tray |
| Launch at login | OFF | Launch at login (LaunchAgent) |
| Actions in the ⋯ menu | Claude Desktop / ChatGPT (Codex) / GitHub / Pull Requests | Moves the chosen actions from the row buttons into the ⋯ menu |

- To call it from another launcher or a CLI: Show on launch = ON / Launch at login = OFF / Hotkey = removed
- To call it with the hotkey: Show on launch = OFF / Launch at login = ON / Hotkey = set

Hotkey and Show on launch are saved in `~/Library/Application Support/<identifier>/settings.json`. For Launch at login the OS side (`~/Library/LaunchAgents/<app name>.plist`) is the source of truth, and the file does not hold it.

```json
{
  "hotkey": "ctrl+alt+space",
  "show_window_on_launch": true
}
```

If the `hotkey` key is missing, the default hotkey is used; if it is `null`, nothing is registered.
Saving writes to a temporary file (`settings.json.tmp`) and then replaces the file.

##### Config shared between machines (config.toml)

The default actions and the contents of the ⋯ menu are saved in `~/.config/development-starter/config.toml` (on Windows too: `%USERPROFILE%\.config\...`).
It may be edited by hand.

```toml
menu-actions = ["claude-desktop", "codex", "github", "github-prs"]

[projects."~/workspace/my-project"]
default-action = "vscode"
```

- Action names: `orca` / `vscode` / `beckwell` / `claude-desktop` / `codex` / `astragal` / `dagscape` / `github` / `github-prs` / `copy-path` (`copy-path` only in `menu-actions`)
- Without `menu-actions`, the four above are used. With an empty list, every action is a row button
- The key of a project is written with `~` for the home directory and `/` as the separator, so that the same file works on other machines
- An unknown action name, and `orca` / `dagscape` for a project that is not a git repository, are treated as no setting
- It is read again every time the window gains the focus
- Rewriting it keeps comments and unknown keys. If the file is a symlink, the file it points to is rewritten
- A change that cannot be made without touching other keys (for example dotted keys inside an inline table) is an error that asks to edit the file by hand
- If it is not written as expected, the error is shown in the snackbar (under the item in the settings window) and the file is not rewritten

Combinations allowed as the hotkey (combinations pressed for ordinary text input are refused):

- Anything that includes Ctrl or Cmd
- With Option only (including with Shift), keys that do not input a character (Space, arrows, Enter and so on). On macOS `Option+N` and the like input characters, so letter, digit and symbol keys (including the numeric keypad) are refused
- F keys may be used without a modifier

### Tauri commands

- `get_projects`: scans the workspace folders and gets the list of projects
- `open_vscode`: opens the project in VSCode
- `open_orca`: opens the project in Orca (registers it if it is not registered, makes the worktree active and moves it to the top of the Recent order. On macOS this is done by RPC as described in the "Opening Orca" section)
- `open_beckwell`: opens a chat tab for the directory with `beckwell <dir>`
- `open_claude_desktop`: opens `claude://code/new?folder=<dir>`
- `open_codex`: opens `codex://threads/new?path=<dir>` (ChatGPT.app handles codex://)
- `open_astragal`: opens a new tab with `astragal --working-directory <dir>`
- `open_dagscape`: opens a new window for the repository with `dagscape <dir>` (git repositories only. If there is no `dagscape` command, `open -n -a Dagscape --args <dir>`)
- `open_github`: opens the GitHub project page
- `open_github_prs`: opens the GitHub Pull Requests page
- `hide_window`: hides the main window (with `only_if_unfocused`, only when it has no focus right now)
- `get_settings`: returns the current settings shown in the settings window. The commands below that change a setting return the same thing
- `set_hotkey`: changes the hotkey (pass the chosen modifier keys and key; `null` removes it). If it cannot be registered with the OS, it is not saved, the previous hotkey is restored and an error is returned
- `set_show_window_on_launch` / `set_launch_at_login`: change the respective setting
- `get_user_config`: returns the contents of `config.toml`. The two commands below return the same thing
- `set_default_action`: changes the default action of a project (`null` removes the setting)
- `set_action_in_menu`: puts an action into the ⋯ menu, or takes it out
- `about_info`: the version, the build time (Unix seconds) and the OS's abbreviation of the local time zone at that time, for the About window
- `third_party_notices`: the app's LICENSE followed by THIRD-PARTY-NOTICES.txt (both `include_str!`), for the Third-Party Licenses window

## Dependencies

### Rust (src-tauri/Cargo.toml)

tauri 2.13 with the plugins opener, process, single-instance, global-shortcut, autostart, dialog and updater
(`tauri-plugin-updater` 2.14). Each plugin release requires a minimum tauri minor (for example `tauri-plugin-dialog`
2.9 needs tauri 2.13, `tauri-plugin-updater` 2.14 needs 2.12), so raise tauri, `tauri-build`, the plugins,
`@tauri-apps/api` and `@tauri-apps/cli` together, and keep the minimums in `Cargo.toml` at the versions in
Cargo.lock.

- `tauri-plugin-updater` must stay at 2.13.2 or later: before that, a failed install on macOS could delete the
  installed app (the second rename of the bundle swap had no rollback)
- `@tauri-apps/cli` must stay at 2.11.5 or later: older versions do not write `version:` into the update signatures,
  which `requireSignedVersion` needs
- Upgrading `@tauri-apps/cli` stops `npm run notices` until the NSIS texts are taken again (see "Third-party licenses")

### Node.js (package.json)

The main dependencies are Svelte5, Tailwind4, Vite and so on.

## Development and build

### Development mode

```bash
npm run tauri dev
```

If the installed app is running, single-instance makes the dev build bring the existing window to the front and exit. To run both at the same time, launch with a different identifier.

```bash
npm run tauri dev -- --config '{"identifier":"com.ytyng.development-starter.devtest"}'
# pnpm passes `--` through to tauri, where it is treated as arguments for cargo, so do not add `--`
pnpm tauri dev --config '{"identifier":"com.ytyng.development-starter.devtest"}'
```

### Release build

```bash
npm run tauri build
```

### Local install

```bash
npm run local-deploy
```

Puts a .app signed with Developer ID, notarized and stapled into `/Applications` (it can also be run from `Local deploy` in j-menu).
Needs the notarytool profile `cyberneura-notary` in the Keychain. Environment variables override the defaults: `SIGN_IDENTITY` the signing identity (in the form `Developer ID Application: <name> (<TEAMID>)`), `NOTARY_PROFILE` the notarytool profile, and `DEST_DIR` the install folder.

### Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml
npm run check
npm test        # node --test: tests/*.test.mts (the About build-time line, the capabilities)
npm run notices # regenerate THIRD-PARTY-NOTICES.txt (`bash scripts/generate-third-party-notices.sh --check` only compares)
```

The Rust unit tests cover reading and writing the settings files (`settings.json` and `config.toml`), the hotkey strings, the decisions of the watcher while shown, where to place the window, and sending and receiving the RPC to Orca.
The behavior on screen is checked on a real machine.

### Checking on a real machine

To run it side by side with the installed app, build a debug .app with a different identifier and productName.
The settings file, LaunchAgent and single-instance are then separate from the installed app, and no dev server is needed.

```bash
npx tauri build --debug --bundles app --config '{"identifier":"com.ytyng.development-starter.devtest","productName":"development-starter-devtest"}'
# → src-tauri/target/debug/bundle/macos/development-starter-devtest.app
# The settings are in ~/Library/Application Support/com.ytyng.development-starter.devtest/settings.json
```

- Before launching, create `settings.json`, set `hotkey` to a combination that does not clash with others (for example `ctrl+alt+shift+f11`) and `show_window_on_launch` to `false`.
  The default `Ctrl+Option+Space` can clash with a hotkey registered in another launcher
- `config.toml` is in the same place whatever the identifier, so a test build also changes the everyday config. Launching the binary inside
  the .app directly with `HOME` set to a temporary folder keeps it apart (`settings.json` and the scanned folders move under it too)
- Even when a process is chosen by pid, System Events looks it up again by name. If the executable has the same name as the installed app,
  the installed app is operated instead. Copy the test .app, rename the executable and `CFBundleExecutable`, and sign it again (`codesign --force -s -`)
- The window state can be read with `CGWindowListCopyWindowInfo`. The main window is on layer 25 and the settings window on layer 0
- On a screen where a person is working, do not send synthesized key input. `osascript`'s `keystroke` / `key code` reach the frontmost app,
  so after the window under test is hidden, the input goes to the app being worked in. Operate through accessibility (clicking buttons and menus), and
  send only the hotkey for testing as a key

## Windows

It runs on macOS and Windows (x64). The other sections of this document are written in macOS terms (menu bar, Dock, `Option`, `~/Library`),
and what differs on Windows is collected here. The distributable is an NSIS installer (`development-starter_<version>_x64-setup.exe`, unsigned),
installed per user into `%LOCALAPPDATA%\development-starter\`.

| Item | Behavior on Windows |
|---|---|
| Staying resident | Stays in the notification area. The icon is the app icon. Left click shows the window, right click shows the menu |
| Main window | A normal window, not shown in the taskbar and always on top. Hiding it when it loses the focus is the same |
| Hotkey | The default is the same `Ctrl+Alt+Space`. `Option` is written `Alt` and `Cmd` is written `Win` (most combinations including `Win` are used by the OS and cannot be registered) |
| Showing on the monitor with the cursor | Computed in the physical pixels of the Tauri API. When moved to a monitor with a different scale, the OS resizes the window after the move, so it ends up slightly off center |
| Folders scanned | `%USERPROFILE%\workspace` and `%USERPROFILE%\home-files` |
| Settings file | `%APPDATA%\com.ytyng.development-starter\settings.json` |
| Launch at login | The registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` |
| VSCode | Looks for `%LOCALAPPDATA%\Programs\Microsoft VS Code Insiders\Code - Insiders.exe` → `...\Microsoft VS Code\Code.exe` → `%ProgramFiles%\Microsoft VS Code\Code.exe` in that order |
| Astragal | `%LOCALAPPDATA%\Astragal\astragal.exe`. If missing, `astragal` on the PATH |
| Orca / Beckwell / Dagscape | Calls `orca` / `beckwell` / `dagscape` on the PATH (if not installed, the failure is shown in the snackbar) |
| Claude Desktop / ChatGPT (Codex) / GitHub | Passes the URL to the OS to open (`claude://` / `codex://` open if that app is installed) |

Features disabled on Windows:

- Highlighting the projects open in VSCode (there is no `pgrep` / `lsof`. `get_open_vscode_project_paths` returns nothing)
- Moving to the top of Orca's Recent order (`orca-recently` is a shell script) and bringing Orca to the front (`open -a Orca`)
- Showing above full-screen apps, the key-input watcher and clipping the corners round (all of them are NSPanel features. `panel.rs` is compiled only on macOS)

Implementation notes:

- Build external commands with `command()`. When a GUI app calls a console program (git and so on), a console window appears on every call,
  so `CREATE_NO_WINDOW` is set
- Unix candidate paths such as `/usr/local/bin/...` are not used on Windows (`#[cfg(not(windows))]`). On Windows they point at the root of the current drive
  (`C:\usr\local\bin\...`), which can be a place where other users can put executables. `find_command` also does not choose candidates that are not absolute paths
- Read the home directory with `config::home_dir` (Windows has no `HOME`, but `USERPROFILE`)
- Build: `npx tauri build --bundles nsis` → `src-tauri/target/release/bundle/nsis/`. Running it with `/S` installs silently
- The GitHub Actions `test` / `build` run on both macOS and Windows

## Technical notes

### Tauri's synchronous commands run on the main thread

A synchronous (non-async) `#[tauri::command]` function runs on the main thread (the UI event loop).
If a synchronous command calls an external process (`pgrep` / `lsof` and so on) or does other blocking work,
the window freezes during that work even if the frontend does not `await` it. Make commands that include blocking work
`async fn`, and move the work to a dedicated thread with `tauri::async_runtime::spawn_blocking`.

The settings commands (`set_hotkey` and so on) are an exception and stay synchronous. What they save is a small local file, and
moving them to another thread would race with the hotkey registration state (`HotkeyState`) read and written on the main thread.

### Opening Orca

The `orca` CLI starts Electron / Node on every call, so one call takes 0.6–1.5 seconds. Calling the CLI 5–6 times in a row takes about 4 seconds.
So on macOS, the RPC is sent directly to the socket of the runtime that the CLI uses internally (`orca_rpc.rs`). One call returns in a few ms.

- The socket and the auth token are read from `~/Library/Application Support/orca/orca-runtime.json` (under `ORCA_USER_DATA_PATH` if set).
  If the directory holding the socket is not ours, or anyone other than us has any permission on it (read, write, execute), the token is not sent.
  When the socket has been moved to `/tmp/.orca-daemon-<uid>/<hash>/`, both levels are checked, as the CLI does
- One JSON per line (`{id, authToken, method, params}`). A `_keepalive` line can come before the response. It connects once per request
- RPCs used: `repo.list` / `status.get` / `repo.add` / `terminal.list` / `terminal.focus` / `terminal.create` / `worktree.set` / `worktree.show`.
  The mapping to the CLI subcommands can be checked in `Orca.app/Contents/Resources/app.asar.unpacked/out/cli` (`terminal switch` is `terminal.focus`)
- Moving to the top of the Recent order sets `lastActivityAt` to now with `worktree.set`. Orca can silently drop items it does not know, so it is read back with `worktree.show` to check
- When the metadata cannot be read, the socket cannot be trusted, or `repo.list` does not respond, Orca is started with `orca open` and it tries again. If the RPC still cannot be used, it does everything with the CLI only
- Even if there is a response, `orca open` is called if `desktopWindowStatus` in `status.get` is not `available`. Orca on macOS keeps running after all its windows are closed,
  and during that time `terminal.focus` fails and the previous worktree shows. `orca open` makes it show a window and waits until it is `available`
- If an RPC along the way fails, only that step is redone with the CLI (`orca repo add` / `orca terminal ...` / `orca-recently`), because the RPC is not a public API and can change with Orca updates.
  But `terminal.focus` / `terminal.create` are not redone after a failure once sent, because redoing them could create the terminal twice
- When Orca is not running, it waits for Orca to start, so it is not faster
- Do not change `ORCA_USER_DATA_PATH` when testing. The `orca` CLI also reads it, so `orca open` makes that directory a new profile and starts a second Orca
- On Windows it is done with the CLI only

### The PATH at GUI launch has no Homebrew

The PATH of a bundled app launched from the Finder / Dock is about `/usr/bin:/bin:/usr/sbin:/sbin`,
without `/opt/homebrew/bin` or `/usr/local/bin`. External CLIs are called by full path (`find_command`).
A `#!/usr/bin/env python3` script would run with the old Python 3.9 bundled with macOS and
fail on newer syntax such as `dict | None`, so Homebrew is added to the front of the child process's PATH when calling it.

### This app is resident: close hides it instead of quitting

The main window's `CloseRequested` is `prevent_close`d and the window is hidden with `hide_main_window`; it is
shown again by the hotkey, the tray, a single-instance launch, or `RunEvent::Reopen` (when opened with `open -a` or from the Finder while running).
It quits with Quit in the tray (Command+Q asks for confirmation; see the "Command+Q asks before quitting" section). So Svelte's
`onMount` runs only the first time. State that should be refreshed every time it is shown again (for example the highlight
of running projects) must be fetched again on gaining the focus with `getCurrentWindow().onFocusChanged`.

While the window is hidden, WebKit heavily throttles `setTimeout` (a 10-second timer
fired after about 29 seconds). Anything removed after a time (the snackbar and so on) must be removed explicitly when hiding.

### The main window is a nonactivating NSPanel

A normal window has to activate the app to receive key input, and if another app is full screen the Space switches.
So at launch `panel::convert` swaps the class of the NSWindow that Tauri created for a subclass of NSPanel (Tauri cannot create an NSPanel).
A nonactivating panel can receive key input without activating the app, and also shows above full-screen apps. When hidden, key input goes back to the previous app.

- Showing is `panel::show` (`orderFrontRegardless` + `makeKeyWindow` + making the WKWebView the first responder), hiding is `panel::hide` (`orderOut`).
  Tauri's `show` / `set_focus` / `hide` are not used (`set_focus` activates the app)
- When opened from the Finder or `open -a`, the app itself has become active. Only in that case, hiding returns to the previous app with `NSApp hide:`, and
  the next show brings it back with `unhideWithoutActivation`. While the settings window is open, the whole app is not hidden, since that window would hide too
- After the swap, tao's TaoWindow methods and data (`focusable`) are no longer used. Tauri's `set_focusable`
  looks up this data by name, so calling it after the swap crashes. Do not call it on the main window
- On an OS where the instance sizes of NSPanel and NSWindow differ, the swap is not done (`AppState.is_panel` is false). The window then works as a normal window with
  `show` + `set_focus` / `hide` + `app.hide`
- It shows in front of other apps (level 25) on every Space, so it hides when it loses the focus. Whether to hide is decided by the frontend
  (`hideIfUnfocusedAndIdle`). The notification of losing the focus can arrive late, so `hide_window` checks that there is no focus at the time it is called
- Showing, hiding and registering the hotkey use AppKit, so they are done on the main thread (`on_main_thread`)
- No title bar or traffic lights are shown (`decorations: false` in `tauri.conf.json`). The window is moved by grabbing the area around the search field
  (`data-tauri-drag-region`). This needs the capability `core:window:allow-start-dragging`
- A window without a title bar has square corners, so `panel::convert` makes the window transparent and clips the content view with a layer with rounded corners.
  The shadow is made from the shape of the content, so it is rebuilt with `invalidateShadow` every time it is shown

### While shown, keep key input reaching the page

`keep_keyboard` runs one thread per showing. Which showing a watcher belongs to is told apart by the `Showing` number, and after hiding or showing again it does nothing.
What to do is decided by `showing::watch_step` (a pure function).

- Right after showing (5 times at 80ms intervals): if the panel is the key window but the WebView is not the first responder, `panel::show` is redone.
  In that state all key input is thrown away
- After that (at 250ms intervals): watch for Siri's input window (`NSCampoLightweightUIHostWindow`) and hide it if it is shown.
  macOS 27 sometimes shows it inside the app, and while it is shown it takes all key input even though the panel answers that it is the key window
- When the panel is not the key window, it does not take key input (it only hides Siri's input window). The user may have moved to another app,
  and taking it would steal it from that app. The watcher can run before the notification of losing the focus, so stopping the watcher on the notification alone does not prevent this.
  If it could not become the key window when shown, it does not take it again either (pressing the hotkey again or clicking the window makes it usable)
- When it loses the focus (`Focused(false)`), the watcher stops

### Not shown in the Dock

The bundle has `LSUIElement` in `src-tauri/Info.plist`, so from launch it is not in the Dock or the app switcher (Tauri merges it automatically).
A dev run has no Info.plist, so `setup` also sets `ActivationPolicy::Accessory`.

### Settings window

The settings window (label `settings`, route `/settings`) is a normal window, opened with Settings… in the tray (`show_settings_window`).
It is created when first opened; on close, `CloseRequested` is `prevent_close`d and it is hidden, and it is reused the next time it opens. When it was created on every open and destroyed,
the closed windows' objects kept remaining. The page stays, so when it is opened again the `settings-shown` event makes it reload the current settings.

- When opening, `set_focus` activates the app and brings it to the front. It is not shown in the Dock even while open. Showing it in the Dock only while it is open
  (switching `ActivationPolicy` to `Regular`) can leave it in the Dock's "recent apps" after it is closed.
  When it has gone behind other windows, choosing Settings… in the tray again brings it to the front
- When closing, after the window is hidden the whole app is hidden (`app.hide`) to return key input to the previous app
- When opening, the main window is hidden. The main window shows in front of other windows, so leaving it shown would cover the settings window

### About and Third-Party Licenses

The tray menu starts with **About development-starter** and **Third-Party Licenses** (on macOS and Windows).
Both open a normal window the same way as Settings (`show_app_window` / `AppWindow` in lib.rs: created on first use,
hidden on close and reused; labels `about` / `licenses`, routes `/about` / `/licenses`, capabilities `capabilities/about.json` / `capabilities/licenses.json`).
Closing one of these windows hides the app only when none of the others is still open.

- About shows `Version N.N.N` and, below it, `(YYYY-mm-dd HH:MM <zone>)`: the build time in the local time zone of the
  machine that shows it (the release is built on GitHub Actions in UTC). `build.rs` embeds `DEVELOPMENT_STARTER_BUILT_AT`
  (Unix seconds, `SOURCE_DATE_EPOCH` if set; on release builds it reruns every time). The zone abbreviation comes from
  `localtime_r`'s `tm_zone` (`about::zone_abbreviation`); do not replace it with `Intl`, which gives `GMT+9` on an
  English-language Mac in Tokyo. On Windows it is `None` and `src/lib/built.ts` falls back to `Intl`. The formatting
  is tested by `npm test` (`tests/built.test.mts`)
- macOS's standard About panel is not used (it can only show `Version X (Y)` on one line). The default app menu (not
  visible, the app is `LSUIElement`) still has its standard About item

### Third-party licenses

The app is distributed as binaries, so `THIRD-PARTY-NOTICES.txt` (repository root) lists the licenses of everything
it bundles. **When you add or upgrade a dependency (npm or Cargo), upgrade `@tauri-apps/cli`, or add a file to
`static/`, run `npm run notices` and commit `THIRD-PARTY-NOTICES.txt`.** Dependabot PRs need the same. The PR CI
(macOS test job) runs `scripts/generate-third-party-notices.sh --check`, and `src-tauri/src/notices.rs` has tests
(direct Rust dependencies at their Cargo.lock versions, listed crates / npm packages exist in the lock files, the
app itself is not listed).

- Needs cargo-about at the version pinned in the script (`CARGO_ABOUT_VERSION`; `cargo install cargo-about --version <it> --locked --features cli`) and `node_modules`. The script runs `vite build` (to `build/`)
- JavaScript: taken from the real client bundle (a plugin in `vite.config.js`, active only when
  `DEVELOPMENT_STARTER_BUNDLED_MODULES_FILE` is set, writes the module IDs). `@tauri-apps/plugin-opener` /
  `plugin-process` are not imported by the page, so they are not listed. The Bootstrap Icons CSS that `app.html`
  loads from a CDN is not in the app
- Rust: cargo-about once per distributed target (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`; `src-tauri/about.toml`), merged
- Native libraries: every `*-sys` / `links` crate must be known to the script (`NATIVE`). `webview2-com-sys` links
  `WebView2LoaderStatic.lib` into the Windows binary
- Windows installer: what the NSIS installer of `@tauri-apps/cli` (the version in package-lock.json) embeds. Upgrading
  `@tauri-apps/cli` stops the script until the texts are taken into `vendor-licenses/tauri-cli@<version>-nsis/`.
  A `bundle.windows.webviewInstallMode` other than `downloadBootstrapper` (the default) also stops it, because the
  installer would then embed Microsoft's WebView2 files
- Also listed: modern-normalize (Tailwind's Preflight is based on it and the tailwindcss package does not ship its
  license) and the vendored source code (`src-tauri/src/quit.rs`, adapted from cyberneura/stashling, MIT)
- License texts that packages do not ship are in `vendor-licenses/` (`vendor-licenses/README.md` says where from)
- `static/` may only contain our own files (`OWN_STATIC` in the script); anything else stops the script
- A GPL / LGPL / AGPL license must not be added to `accepted` in `src-tauri/about.toml` without a human decision

### Capabilities (the ACL of the app commands)

`src-tauri/build.rs` declares every app command (`APP_COMMANDS`, the app manifest), so a window can call only the
app commands its capability allows (`allow-<kebab-case>`). There is one capability per window (`capabilities/main.json`,
`settings.json`, `about.json`, `licenses.json`); the About / Third-Party Licenses windows get only their one read
command and no core permission. **When adding a command, add it to `APP_COMMANDS` and to the capability of the window
that invokes it.** `tests/capabilities.test.mts` (`npm test`) fails when `APP_COMMANDS` differs from
`generate_handler!` or when a capability allows more or less than its page invokes (an invoke with the command name
in a variable must be listed in `DYNAMIC_INVOKES` there).

### Command+Q asks before quitting (macOS, `src-tauri/src/quit.rs`)

Ported from cyberneura/stashling (dagscape → flintkey → stashling); keep them in step. An NSEvent local key monitor
(installed in `setup`) catches Command+Q before the menu. Sent to Settings / About / Third-Party Licenses, it shows a
"Quit development-starter?" sheet on that window; a second Command+Q on the sheet (or Quit) quits. Sent to the main
window (the NSPanel, which hides when it loses the focus and cannot carry a sheet), it shows a free-standing alert
that only its buttons answer. A held-down key does not answer. The questions are numbered (`State { asking, number }`)
so a late Cancel of an earlier question does not clear a newer one.

- The app sets `Menu::default` explicitly (macOS only) and replaces its Quit with a shortcut-less item
  (`quit::MENU_ID`), so a Command+Q the monitor misses does nothing instead of quitting without asking
- The tray menu's Quit quits without asking (it is chosen with the mouse). The Dock / logout path (`terminate:`) is not affected
- The dialog is `tauri-plugin-dialog`. JavaScript does not call it, so it has no capability
- Linux `cargo check` does not compile this file; only the macOS CI does

### Check for Updates… (`src-tauri/src/update.rs`)

**Check for Updates…** in the tray menu (after About and Third-Party Licenses, on macOS and Windows) is the only
check: there is no automatic one. Everything runs in Rust with `tauri-plugin-updater`, so no capability grants an
updater or dialog permission and there is no npm package for either (`tests/capabilities.test.mts` checks both).

- It reads `plugins.updater.endpoints` in `tauri.conf.json` (`releases/latest/download/latest.json`) and verifies the
  download against `plugins.updater.pubkey`; `requireSignedVersion` refuses a signature whose trusted comment has no
  `version:` (latest.json itself is not signed, so an older signed build could otherwise be offered as a newer version)
- The menu item shows the progress (`Checking for Updates…`, `Downloading Update… NN%`, `Installing Update…`) and stays
  disabled until the run and its result alert are over; an `AtomicBool` also drops clicks queued before it was
  disabled. Its label is set through `run_on_main_thread` without waiting: a cross-thread `set_text` waits for the
  main thread, which is inside the menu's tracking loop while the tray menu is open
- Nothing is downloaded or installed without **Install and Restart** (the other button is **Later**). The check times
  out after 30 s and the download after 15 min (the plugin has none of its own, and a stalled connection would leave
  the item disabled)
- The dialogs have no parent window: the main window is a panel that hides when it loses the focus, so they are
  free-standing system alerts (`CFUserNotification` on macOS)
- Restart: `AppHandle::restart()` called off the main thread exits through the event loop, which removes the
  single-instance socket before tauri starts the new version (on macOS with `open -n -g`); a new process that still
  found the socket would hand itself over to the exiting one and quit. The app takes no launch arguments, so reusing
  them is fine. On Windows the plugin starts the NSIS installer and exits the process; the installer starts the app
  again
- On macOS a run outside `development-starter.app` (a dev build) refuses to install: the plugin would take the
  executable's folder for the app and replace it. A build with another identifier (the side-by-side test build in
  "Checking on a real machine") refuses too: it keeps the release endpoint, and installing would turn it into the
  released app
- `tauri-plugin-updater` uses the OS's TLS (`native-tls`: Security.framework / SChannel) and no `zip` feature (only for
  the old zipped update format)

Release side (`.github/workflows/release.yml`):

- Only release builds make the signed update files: `src-tauri/tauri.release.conf.json` (passed with `--config`) turns
  on `bundle.createUpdaterArtifacts`. It stays out of `tauri.conf.json` because the bundler then requires
  `TAURI_SIGNING_PRIVATE_KEY`, and local builds would fail
- The macOS leg builds `--bundles app,dmg` (`--bundles dmg` alone makes no `.app.tar.gz`) and uploads
  `development-starter.app.tar.gz` as `development-starter_<version>_universal.app.tar.gz` with its `.sig`; the Windows
  leg uploads the installer's `.sig` next to it (the updater runs the same installer)
- `plan` stops before creating the draft when `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` are
  missing. The key is kept in 1Password: losing it means installed apps can no longer be updated, and replacing the
  pubkey after a release locks out every installed version
- The publish job downloads the draft's update files and `.sig`s, and `scripts/make-latest-json.sh` verifies every
  signature against `plugins.updater.pubkey` (key id, Ed25519 over the file, trusted comment, `version:` equal to the
  release) before writing `latest.json`; a private key that does not match the pubkey is only a warning in the build,
  so this is what stops such a release. Then latest.json is attached and the Release published
- Publishing marks the Release Latest only when the current Latest is not newer, since Check for Updates follows
  `releases/latest`; when Latest cannot be read (other than 404) it stops instead of guessing
- Users of a version without Check for Updates (0.8.x and older) have to update by hand once (dmg / installer, or
  `brew upgrade --cask development-starter`)

To try it locally (keep the release identifier, which the side-by-side test build changes, and quit the installed app
first, or single-instance hands the test build's launch to it), generate a throwaway key (`npx tauri signer generate --ci -p <pw> -w <file>`), build the new version
with `TAURI_SIGNING_PRIVATE_KEY=<file>` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD=<pw>`, `--bundles app --config
src-tauri/tauri.release.conf.json` and a `--config` that sets that key's `pubkey`, and an old one with a lower `version`,
an `http://127.0.0.1:<port>/latest.json` endpoint and `dangerousInsecureTransportProtocol: true`. Write `latest.json` by
hand (`darwin-aarch64` / `darwin-x86_64` with the `.app.tar.gz` URL and the `.sig` contents) and serve it with the
`.app.tar.gz`.

### Hotkey

The hotkey is chosen in the settings window (checkboxes for the modifier keys + a list for the key + Apply). It is not recorded by pressing keys,
because that picks up any key pressed while the window has the focus, and an unintended combination gets registered.
Applying on every choice would register the combinations in between, so `set_hotkey` is called only when Apply is pressed.

The chosen combination is turned into a string in the form `ctrl+alt+space` with `hotkey::to_text` and saved, and turned back with `hotkey::combination` for display.
The values of the key list (`KEYS` in `src/routes/settings/+page.svelte`) must be the same as the key names that `hotkey::combination` returns.

`tauri-plugin-global-shortcut` calls the hotkey handler while holding its own lock, and takes the same lock for registering and unregistering.
The handler is called on the main thread and `on_main_thread` runs on the spot, so registering or unregistering a hotkey inside the work called from the handler
(`toggle_main_window` and the showing and hiding beyond it) freezes. Do not call `apply_hotkey` and the like there.

### The window is shown on the monitor with the mouse cursor

Before showing in `show_main_window`, if the window belongs to another monitor (decided by the monitor with the largest overlapping area),
it is moved to the center of the work area of the monitor with the cursor. An axis larger than the work area is shrunk to the size of the work area.
If it belongs to the same monitor, the position the user put it in is kept. It is not moved during native full screen.
The monitors and the cursor are read in points from AppKit (`NSScreen` / `NSEvent::mouseLocation`), not from the Tauri API, and computed with `placement::place`,
because the Tauri API returns values multiplied by a scale that differs per monitor, and on macOS in tauri-runtime-wry 2.10 and earlier `work_area` has y off by the height of the menu bar.
The move is also done synchronously with `NSWindow::setFrame:display:`, because Tauri's `set_position` is asynchronous and the show / `unminimize` right after takes effect first at the original position.
`NSScreen` can be used only on the main thread, so `show_main_window` is called from the main thread (the single-instance callback moves there with `run_on_main_thread`).

### The tooltips of the action buttons are our own

The row's action buttons have `data-tooltip` instead of `title`. The native `title` has a delay before it shows, so
a `mouseover` on the document in `+page.svelte` picks up elements with `data-tooltip` and shows a `position: fixed` bubble immediately.
It is fixed so that it is not clipped by the list's scroll area (overflow).
The button row is placed sticking out a little above the top edge of the row, but only for the first row it is placed inside the row, since the scroll area would clip it.

### No white screen at launch

The main window is created with `visible: false` / `backgroundColor` / `theme: Dark` in `tauri.conf.json`,
and Rust's `on_page_load` shows it after the first load completes (if it has not been shown after 5 seconds, it tries to show it again).
If Show the main window on launch in the settings is OFF, neither shows it.
The background color is also written inline on `<html>` / `<body>` in `app.html`, so it is dark before Tailwind's CSS loads.

## Coding rules

- For how to use Tauri2, Svelte5 and Tailwind4, refer to the Context7 MCP server
- Rust code follows standard Rust style
- Do not create lines that contain only whitespace
- Repository text is written in English: docs, code comments, commit messages and PR text, and UI text. The only exceptions are test data, literal Japanese that the app handles, and `.claude/` (kept in Japanese)
