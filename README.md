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

### Text only

```shell
development-starter
```

A single button that copies `Hello, World!` is shown.

### Multi-line text (--multiline, -m)

```shell
development-starter
```

The text is split on newlines, and a copy button is shown for each line.

### Split on empty lines (--split-empty-line, -s)

```shell
development-starter
```

The text is split on single empty lines, and a copy button is shown for each section.

#### Split on a given number of empty lines

```shell
# Split on 2 or more empty lines
development-starter

# This form also works
development-starter
```

Giving a number splits the text on that many or more consecutive empty lines.

### JSON format (--json, -j)

```shell
development-starter
```

Takes input in JSON format and shows buttons based on each object's `label` and `text` fields.

## Tests

The project includes test scripts for checking the behavior:

```shell
# Simple text
./tests/simple-text.sh

# Multi-line text (split on empty lines)
./tests/multi-line-text.sh

# JSON format
./tests/json.sh
```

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
