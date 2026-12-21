# development-starter

このアプリは、${HOME}/workspace 内のプロジェクトを素早く開くためのランチャーアプリです。

## 対応 OS

macOS と Windows (x64)。GitHub の Release に、macOS の dmg と Windows のインストーラー (`development-starter_<version>_x64-setup.exe`) がある。

Windows では次のとおり動く。

- タスクトレイに常駐する (左クリックでウインドウを表示、右クリックでメニュー)。ホットキーの既定は `Ctrl+Alt+Space`
- `%USERPROFILE%\workspace` と `%USERPROFILE%\home-files` のフォルダを一覧に出す
- VSCode / Astragal / Claude Desktop / ChatGPT (Codex) / GitHub ページを開ける。Orca / Beckwell / Dagscape は PATH にコマンドがあれば開ける
- 次の機能は無い: VSCode で開いているプロジェクトのハイライト、Orca の Recent 順の先頭への移動と前面化、フルスクリーンのアプリの上への表示
- インストーラーは署名していないので、実行時に SmartScreen の警告が出る

## About, quitting

- **About development-starter** in the menu bar (tray) icon's menu shows the version and the time of the build, in the local time zone of your machine.
- On macOS, Command+Q asks before quitting (a sheet on the Settings / About / Third-Party Licenses window; a separate alert from the launcher window). Press Command+Q again on the sheet, or choose Quit, to quit. Quit development-starter in the menu bar icon's menu quits without asking.

## インストール・ビルド

### 開発環境のセットアップ

```shell
npm install
```

### 開発モードでの起動

```shell
npm run tauri dev
```

### リリースビルド

```shell
npm run tauri build
```

ビルド後の実行ファイルは `src-tauri/target/release/development-starter` に作成されます。

Windows のインストーラーは `npx tauri build --bundles nsis` で `src-tauri/target/release/bundle/nsis/` に作成されます。

## 使い方

### テキストのみ

```shell
development-starter
```

`Hello, World!` をコピーするボタンが 1つだけ表示されます。

### 複数行テキスト（--multiline, -m）

```shell
development-starter
```

改行で分割し、各行に対してコピーするボタンが表示されます。

### 空行で分割（--split-empty-line, -s）

```shell
development-starter
```

1行の空行で分割し、各セクションに対してコピーするボタンが表示されます。

#### 指定した数の空行で分割

```shell
# 2行以上の空行で分割
development-starter

# 以下の書き方も可能
development-starter
```

数値を指定することで、その数以上の連続する空行でテキストを分割できます。

### JSON形式（--json, -j）

```shell
development-starter
```

JSON形式で入力を受け取り、各オブジェクトの`label`と`text`フィールドに基づいてボタンを表示します。

## テスト

プロジェクトには動作確認用のテストスクリプトが含まれています：

```shell
# シンプルなテキスト
./tests/simple-text.sh

# 複数行テキスト（空行での分割）
./tests/multi-line-text.sh

# JSON形式
./tests/json.sh
```

## ライセンス

MIT License。[LICENSE](LICENSE) を参照。

## Third-party licenses

The licenses of the open source libraries that development-starter bundles (npm packages in the web view, Rust crates, statically linked native libraries, and what the Windows installer embeds) are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). In the app, choose **Third-Party Licenses** in the menu bar (tray) icon's menu, directly below About; it shows development-starter's own license first.

After adding or upgrading a dependency (npm or Cargo), or changing a file in `static/`, regenerate the file and commit it:

```shell
cargo install cargo-about --version 0.9.2 --locked --features cli   # once
npm run notices
```

The PR CI runs `bash scripts/generate-third-party-notices.sh --check` and fails when the committed file is out of date.
