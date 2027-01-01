# development-starter

This app is a launcher for quickly opening the projects in ${HOME}/workspace.

## Supported OSes

macOS and Windows (x64). The GitHub Releases have a macOS dmg and a Windows installer (`development-starter_<version>_x64-setup.exe`).

On Windows it works as follows.

- It stays in the notification area (left click shows the window, right click shows the menu). The default hotkey is `Ctrl+Alt+Space`
- It lists the folders in `%USERPROFILE%\workspace` and `%USERPROFILE%\home-files`
- It can open VSCode / Astragal / Claude Desktop / ChatGPT (Codex) / GitHub pages. Orca / Beckwell / Dagscape can be opened if their commands are on the PATH
- These features are missing: highlighting the projects open in VSCode, moving the chosen project to the top of Orca's Recent list and bringing Orca to the front, and showing above full-screen apps
- The installer is not signed, so SmartScreen shows a warning when it runs

## About, updates, quitting

- **About development-starter** in the menu bar (tray) icon's menu shows the version and the time of the build, in the local time zone of your machine.
- **Check for Updates…** in the same menu looks for a newer release on GitHub. When there is one, it asks first, then downloads and installs it and restarts development-starter. It never checks on its own. Versions before 0.9.0 do not have it: update those once by hand (the dmg / installer from the Releases page, or `brew upgrade --cask development-starter`).
- On macOS, Command+Q asks before quitting (a sheet on the Settings / About / Third-Party Licenses window; a separate alert from the launcher window). Press Command+Q again on the sheet, or choose Quit, to quit. Quit development-starter in the menu bar icon's menu quits without asking.

## Install and build

### Setting up the development environment

```shell
npm install
```

### Running in development mode

```shell
npm run tauri dev
```

### Release build

```shell
npm run tauri build
```

The built executable is created at `src-tauri/target/release/development-starter`.

The Windows installer is created in `src-tauri/target/release/bundle/nsis/` with `npx tauri build --bundles nsis`.

## Usage

development-starter lists the folders directly under `~/workspace` and `~/home-files` (names starting with `.` left out), most recently modified first, and opens the one you choose in another tool. It lives in the menu bar (the notification area on Windows) and is not in the Dock.

1. Show the window with the hotkey (`Ctrl+Option+Space` by default), with **Show development-starter** in the menu bar icon's menu, or by opening the app again. The hotkey hides it again (when the window has lost the keyboard to another app, it takes it back instead).
2. Type to narrow the list. The search looks at folder names, ignores case, spaces and `-` `_` `.`, and lists names that start with the text before names that only contain it.
3. Move with `↑` `↓` (or `Ctrl+N` / `Ctrl+P`) and press a key:

| Key | What it does with the selected project |
| --- | --- |
| `Enter` | runs its default action: Orca (VSCode when the folder is not a git repository), unless you chose another one |
| `Shift+Enter` / `Ctrl+V` | opens it in VSCode (its `.code-workspace` file, when the folder has one) |
| `Option+Enter` / `Ctrl+B` | opens a chat tab for it in Beckwell |
| `Ctrl+O` | opens it in Orca (git repositories only) |
| `Ctrl+A` | opens a tab for it in Astragal |
| `Ctrl+D` | opens it in a new Dagscape window (git repositories only) |
| `Ctrl+C` | starts a Claude Code session for it in Claude Desktop |
| `Ctrl+G` | starts a Codex thread for it in ChatGPT |
| `Ctrl+H` | opens the GitHub page of its `origin` remote (`github.com/ytyng/<folder name>` when it has none) |
| `Ctrl+R` | opens the GitHub pull requests page of the same repository |

`Esc` hides the window. Clicking a row does the same as `Enter`. Pointing at a row shows a button for each of these and one that copies the folder's path; some of them are in the **⋯** menu at the right end.

- **⋯** → **Default action...** chooses what `Enter` and a click do for that project. **Reset to default** undoes it. The bottom of the window shows what `Enter` does for the selected project. A project whose default action you changed has a label with its name, and the button of that action (or **⋯**, when it is in that menu) has a different color.
- A project that is open in VSCode has its name in yellow with an **Editing** label (macOS only). **.code-workspace** marks a folder with a VSCode workspace file.
- When the action works, the window hides and the search is cleared. When it fails, the window stays and the reason is shown at the bottom for 8 seconds. The window also hides when it loses the focus, except while an action runs or a failure is shown.
- The list is read when the app starts. `Backspace` in the empty search field reloads it; a scan of the folders starts in the background when the last one is more than 30 seconds old, so press it again a moment later to see folders added since then.
- Orca, Beckwell and Astragal are reached through their command line tools (`orca`, `beckwell`, `astragal`); Dagscape through `dagscape`, or on macOS the app when the command is not installed. Claude Desktop and ChatGPT are opened through their `claude://` / `codex://` links.

**Settings…** in the menu bar icon's menu sets the hotkey, whether the window shows when the app starts, whether the app starts at login, and which actions are in the **⋯** menu.

The default actions and the contents of the **⋯** menu are saved in `~/.config/development-starter/config.toml`. Projects are written with `~`, so you can share the file between machines:

```toml
menu-actions = ["claude-desktop", "codex", "github", "github-prs"]

[projects."~/workspace/my-project"]
default-action = "vscode"
```

## Tests

```shell
npm test                                     # tests/*.test.mts: the About build time, the window capabilities
npm run check                                # svelte-check
npm run build                                # cargo test needs the built frontend
cargo test --manifest-path src-tauri/Cargo.toml
bash scripts/generate-third-party-notices.sh --check   # needs cargo-about 0.9.2 (see Third-party licenses)
```

The behaviour on screen is checked by hand on a real machine.

## License

MIT License. See [LICENSE](LICENSE).

## Third-party licenses

The licenses of the open source libraries that development-starter bundles (npm packages in the web view, Rust crates, statically linked native libraries, and what the Windows installer embeds) are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). In the app, choose **Third-Party Licenses** in the menu bar (tray) icon's menu, directly below About; it shows development-starter's own license first.

After adding or upgrading a dependency (npm or Cargo), or changing a file in `static/`, regenerate the file and commit it:

```shell
cargo install cargo-about --version 0.9.2 --locked --features cli   # once
npm run notices
```

The PR CI runs `bash scripts/generate-third-party-notices.sh --check` and fails when the committed file is out of date.
