
# development-starter プロジェクト詳細

## 概要

${HOME}/workspace 内のプロジェクトを素早く開くためのランチャー Tauri アプリケーション。VSCode や iTerm での開発環境起動、GitHub ページアクセスをキーボードショートカットで高速実行可能。
メニューバー (トレイ) に常駐し、Dock には出ない。ウインドウはホットキー・トレイ・もう一度起動する、のどれでも表示できる。
macOS と Windows で動く (Windows で違うところは「Windows」の節)。

## フレームワーク・技術スタック

- **Tauri2**: デスクトップアプリケーションフレームワーク
- **Svelte5**: フロントエンドフレームワーク  
- **Tailwind4**: CSS フレームワーク
- **Rust**: バックエンド言語
- **clap**: Rust のコマンドライン引数パーサー

## プロジェクト構成

```
development-starter/
├── src/                    # Svelte フロントエンド
│   ├── routes/
│   │   ├── +page.svelte   # メインページ
│   │   ├── settings/+page.svelte # 設定ウインドウ
│   │   ├── about/+page.svelte # About window (version and build time)
│   │   ├── licenses/+page.svelte # Third-Party Licenses window
│   │   ├── Help.svelte    # ヘルプコンポーネント
│   │   └── TextCard.svelte # テキストカードコンポーネント
│   └── app.html
├── src-tauri/              # Tauri バックエンド
│   ├── src/
│   │   ├── lib.rs         # メインロジック
│   │   ├── about.rs       # About: version, build time, time zone abbreviation
│   │   ├── notices.rs     # Third-Party Licenses (embedded LICENSE + THIRD-PARTY-NOTICES.txt)
│   │   ├── quit.rs        # Command+Q asks before quitting (macOS)
│   │   ├── orca_rpc.rs    # Orca のランタイムのソケットへの RPC (macOS)
│   │   ├── panel.rs       # メインウインドウを NSPanel にする (macOS)
│   │   ├── showing.rs     # 表示中のキー入力の見張りの判定
│   │   ├── settings.rs    # 設定ファイルの読み書き
│   │   ├── hotkey.rs      # ホットキーの文字列の読み書き
│   │   ├── placement.rs   # ウインドウを置く位置の計算
│   │   └── main.rs        # エントリーポイント
│   ├── Info.plist         # LSUIElement (Dock に出さない)
│   └── Cargo.toml         # Rust 依存関係
├── tests/                  # テストスクリプト
└── build/                  # ビルド出力
```

## 主要機能

### アイコン作成情報

アプリアイコンは icon-creator MCP を使用して作成：

```
pictogram: "code"
background_color: "#4a6b5a" (緑と青の中間色)
pictogram_color: "#ffffff" (白)
size: 1024
margin_percent: 10
```

macOS 用の `icon.icns` / `Assets.car` / `IconInfo.plist` は、app-icon-sizing スキルの `macos-icon.swift` で作る
(Xcode と `rsvg-convert` が要る)。`iconutil` や `tauri icon` の `icon.icns` は使わない。`Assets.car` を同梱しないと、
macOS 27 の小さい一覧 (システム設定など) でアイコンが明るい台座の中に縮んで出る。

- `src-tauri/icons/source/mac-large.png`: 上の設定で作った 1024x1024 の基準画像
- `src-tauri/icons/source/app-icon-small.svg`: 16pt / 32pt (@1x) 用。背景を端まで広げ、図柄を大きくしている

```bash
ICON_SKILL=~/.claude/skills/app-icon-sizing scripts/build-macos-icon.sh
```

Windows 用の `src-tauri/icons/icon.ico` (exe・タスクバー・タスクトレイ) は `margin_percent: 0` で作る。
Windows は余白を足さないので、余白があるとアイコンが小さく見える。

```bash
URL=$(ytyng-media-cli get_icon_creator_url --pictogram=code --background-color="#4a6b5a" --pictogram-color="#ffffff" --size=1024 --margin-percent=0 | tail -1)
curl -fsSL "$URL" -o /tmp/development-starter-icon-windows.png
npx tauri icon /tmp/development-starter-icon-windows.png -o /tmp/development-starter-icons-windows
cp /tmp/development-starter-icons-windows/icon.ico src-tauri/icons/
```

トレイのアイコンは `src-tauri/icons/tray-template.svg` (アプリアイコンと同じ `< >`) から作る。黒と透明だけのテンプレート画像。

```bash
rsvg-convert -w 44 -h 44 src-tauri/icons/tray-template.svg -o src-tauri/icons/tray-template.png
```

### 主要機能

- **プロジェクト検索**: インクリメンタル検索でプロジェクトを素早く絞り込み
- **アプリケーション起動**: Orca / VSCode / Beckwell / Claude Desktop / ChatGPT (Codex) / Astragal / Dagscape を選択プロジェクトで起動
- **GitHub 連携**: プロジェクトの GitHub ページ・PR ページを開く
- **キーボード操作**: 全機能をキーボードショートカットで実行可能
- **常駐**: メニューバー (トレイ) に常駐する。トレイのメニューは About development-starter / Third-Party Licenses / Show / Settings… / Quit
- **ホットキー**: どのアプリからでもウインドウを出し入れできる (既定は `Ctrl+Option+Space`)
- **設定**: ホットキー / 起動時にウインドウを表示するか / ログイン時に起動するか

#### キーボードショートカット

- `↑↓` / `Ctrl+N` `Ctrl+P`: プロジェクト選択移動
- `Enter`: Orca で開く (git リポジトリでなければ VSCode)
- `Shift+Enter`: VSCode で開く
- `Option+Enter`: Beckwell で開く
- `Ctrl+O`: Orca / `Ctrl+V`: VSCode / `Ctrl+B`: Beckwell / `Ctrl+A`: Astragal / `Ctrl+D`: Dagscape
- `Ctrl+C`: Claude Desktop / `Ctrl+G`: ChatGPT (Codex)
- `Ctrl+H`: GitHub ページ / `Ctrl+R`: GitHub Pull Requests ページ
- `Esc`: ウインドウを隠す

#### アクション実行時の挙動

プロジェクトに対するアクション (アプリ起動・GitHub ページ・パスのコピー) は、キーボード・行クリック・行右下のボタンのどれから実行しても `runAction` を通り、同じ挙動になる。

- 実行中は対象の行を暗くしてスピナーを表示し、他のアクションを受け付けない
- 成功したらウインドウを隠し、検索を解除する
- 失敗したらウインドウを隠さず、行の表示をすぐに戻し、失敗理由を画面下部のスナックバーに 8 秒間表示する
- 10 秒経っても終わらなければ、行の表示を戻して他のアクションを受け付ける (処理は継続し、後から成功すればウインドウを隠す)
- 10 秒を超えたアクションは、その後に別のアクションが始まっていたら、完了しても画面に何もしない
- 実行中にウインドウが隠された時 (Esc / ホットキー) も、そのアクションは完了しても画面に何もしない (出し直したウインドウを隠したり、前の表示での失敗を出したりしないため)

#### ウインドウの表示と非表示

- 表示する方法: ホットキー / トレイの Show / アプリをもう一度起動する (バイナリの直接起動でも `open -a` でも)
- ホットキーは表示と非表示を切り替える。表示中でもキー入力を受け取っていなければ、隠さずに受け取り直す
- フォーカスを失ったら隠す。ただしアクションの実行中と失敗のスナックバーの表示中は隠さず、それが終わった時にフォーカスが無ければ隠す
- 隠した時は、検索・スナックバーを片付ける

#### 設定

設定は別の通常のウインドウで、トレイのメニューの Settings… から開く。チェックボックスの 2 項目はその場で、ホットキーは Apply を押した時に反映・保存する。

| 項目 | 既定 | 内容 |
|---|---|---|
| Hotkey | `Ctrl+Option+Space` | ウインドウを出し入れするホットキー。修飾キーをチェックボックスで、キーをリストで選び、Apply で反映する。キーに No hotkey を選ぶと解除 |
| Show the main window on launch | ON | OFF なら、起動してもウインドウを出さずトレイだけに出る |
| Launch at login | OFF | ログイン時に起動する (LaunchAgent) |

- 他のランチャーや CLI から呼び出す使い方: Show on launch = ON / Launch at login = OFF / Hotkey = 解除
- ホットキーで呼び出す使い方: Show on launch = OFF / Launch at login = ON / Hotkey = 設定する

Hotkey と Show on launch は `~/Library/Application Support/<identifier>/settings.json` に保存する。Launch at login は OS 側 (`~/Library/LaunchAgents/<アプリ名>.plist`) が正で、ファイルには持たない。

```json
{
  "hotkey": "ctrl+alt+space",
  "show_window_on_launch": true
}
```

`hotkey` のキーが無ければ既定のホットキーになり、`null` なら登録しない。
保存は一時ファイル (`settings.json.tmp`) に書いてから置き換える。

ホットキーにできる組み合わせ (普通の文字入力で押す組み合わせは断る):

- Ctrl か Cmd を含むもの
- Option だけ (Shift 付きも含む) なら、文字を入力しないキー (Space・矢印・Enter など)。macOS では `Option+N` などが文字の入力になるので、文字・数字・記号のキー (テンキーを含む) は断る
- F キーは修飾キー無しでもよい

### Tauri コマンド

- `get_projects`: ワークスペースフォルダをスキャンしてプロジェクト一覧を取得
- `open_vscode`: VSCode でプロジェクトを開く
- `open_orca`: Orca でプロジェクトを開く (未登録なら登録し、ワークツリーをアクティブにして Recent 順の先頭に移動する。macOS では「Orca を開く処理」の節のとおり RPC で行う)
- `open_beckwell`: `beckwell <dir>` でそのディレクトリのチャットタブを開く
- `open_claude_desktop`: `claude://code/new?folder=<dir>` を開く
- `open_codex`: `codex://threads/new?path=<dir>` を開く (ChatGPT.app が codex:// を持つ)
- `open_astragal`: `astragal --working-directory <dir>` で新しいタブを開く
- `open_dagscape`: `dagscape <dir>` でそのリポジトリの新しいウインドウを開く (git リポジトリのみ。`dagscape` コマンドが無ければ `open -n -a Dagscape --args <dir>`)
- `open_github`: GitHub プロジェクトページを開く
- `open_github_prs`: GitHub Pull Requests ページを開く
- `hide_window`: メインウインドウを隠す (`only_if_unfocused` なら、今フォーカスが無い時だけ)
- `get_settings`: 設定ウインドウに出す今の設定を返す。以下の設定を変えるコマンドも同じものを返す
- `set_hotkey`: ホットキーを変える (選んだ修飾キーとキーを渡す。`null` で解除)。OS に登録できなければ保存せず、前のホットキーへ戻してエラーを返す
- `set_show_window_on_launch` / `set_launch_at_login`: それぞれの設定を変える
- `about_info`: the version, the build time (Unix seconds) and the OS's abbreviation of the local time zone at that time, for the About window
- `third_party_notices`: the app's LICENSE followed by THIRD-PARTY-NOTICES.txt (both `include_str!`), for the Third-Party Licenses window

## 依存関係

### Rust (src-tauri/Cargo.toml)

```toml
[dependencies]
tauri = { version = "2", features = ["tray-icon", "image-png"] }
tauri-plugin-opener = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tauri-plugin-single-instance = "2"
tauri-plugin-global-shortcut = "=2.3.1"
tauri-plugin-autostart = "=2.5.1"
```

`tauri-plugin-global-shortcut` と `tauri-plugin-autostart` は、tauri 2.8 で使える最後の版に固定している。
これより新しい版は tauri 2.10 以降を要求し、cargo が tauri 2.10 を選ぶと `tauri-runtime` と `tauri-runtime-wry` が
コンパイルできない組み合わせに解決される。版を上げる時は tauri 本体を 2.12 以降 (依存を `~` で固定している) へ一緒に上げる。

### Node.js (package.json)

主要な依存関係は Svelte5, Tailwind4, Vite など。

## 開発・ビルド

### 開発モード

```bash
npm run tauri dev
```

インストール済みのアプリが起動していると、single-instance により dev ビルドは既存のウインドウを前面に出して終了する。両方を同時に動かす時は identifier を変えて起動する。

```bash
npm run tauri dev -- --config '{"identifier":"com.ytyng.development-starter.devtest"}'
# pnpm は `--` をそのまま tauri に渡し、cargo への引数扱いになるので `--` を付けない
pnpm tauri dev --config '{"identifier":"com.ytyng.development-starter.devtest"}'
```

### リリースビルド  

```bash
npm run tauri build
```

### ローカルインストール

```bash
npm run local-deploy
```

Developer ID で署名・公証・staple した .app を `/Applications` に入れる (j-menu の `Local deploy` からも実行できる)。
Keychain に notarytool のプロファイル `cyberneura-notary` が必要。`SIGN_IDENTITY` (`Developer ID Application: <名前> (<TEAMID>)` 形式) / `NOTARY_PROFILE` / `DEST_DIR` 環境変数で上書きできる。

### テスト

```bash
cargo test --manifest-path src-tauri/Cargo.toml
npm run check
npm test        # node --test: tests/*.test.mts (the About build-time line, the capabilities)
npm run notices # regenerate THIRD-PARTY-NOTICES.txt (`bash scripts/generate-third-party-notices.sh --check` only compares)
```

Rust の単体テストは、設定ファイルの読み書き・ホットキーの文字列・表示中の見張りの判定・ウインドウを置く位置・Orca への RPC の送受信を対象にしている。
画面の動作は実機で確認する。

### 実機での検証

インストール済みのアプリと並べて動かす時は、identifier と productName を変えた debug の .app を作る。
設定ファイル・LaunchAgent・single-instance がインストール済みのアプリと別になり、dev サーバーも要らない。

```bash
npx tauri build --debug --bundles app --config '{"identifier":"com.ytyng.development-starter.devtest","productName":"development-starter-devtest"}'
# → src-tauri/target/debug/bundle/macos/development-starter-devtest.app
# 設定は ~/Library/Application Support/com.ytyng.development-starter.devtest/settings.json
```

- 起動する前に `settings.json` を作り、`hotkey` を他と重ならない組み合わせ (例: `ctrl+alt+shift+f11`) に、`show_window_on_launch` を `false` にしておく。
  既定の `Ctrl+Option+Space` は、他のランチャーに登録してあるホットキーと重なることがある
- ウインドウの状態は `CGWindowListCopyWindowInfo` で読める。メインウインドウは layer 25、設定ウインドウは layer 0
- 人が作業している画面では、キー入力を合成して送らない。`osascript` の `keystroke` / `key code` は最前面のアプリに届くので、
  検証用のウインドウが隠れた後は作業中のアプリに入力される。操作はアクセシビリティ経由 (ボタン・メニューのクリック) で行い、
  送るキーは検証用のホットキーだけにする

## Windows

macOS と Windows (x64) で動く。この文書の他の節は macOS の表記 (メニューバー・Dock・`Option`・`~/Library`) で書いてあり、
Windows で違うところをここにまとめる。配布物は NSIS インストーラー (`development-starter_<version>_x64-setup.exe`、署名なし) で、
ユーザー単位で `%LOCALAPPDATA%\development-starter\` に入る。

| 項目 | Windows での動作 |
|---|---|
| 常駐 | タスクトレイに常駐する。アイコンはアプリアイコン。左クリックでウインドウを表示、右クリックでメニュー |
| メインウインドウ | 通常のウインドウを、タスクバーに出さず常に手前に出す。フォーカスを失ったら隠すのは同じ |
| ホットキー | 既定は同じ `Ctrl+Alt+Space`。表記は `Option` → `Alt`、`Cmd` → `Win` (`Win` を含む組み合わせの多くは OS が使っていて登録できない) |
| カーソルのあるモニターへ出す | Tauri の API の物理ピクセルで計算する。scale の違うモニターへ移した時は、移した後に OS がウインドウの大きさを変えるので中央から少しずれる |
| スキャンするフォルダ | `%USERPROFILE%\workspace` と `%USERPROFILE%\home-files` |
| 設定ファイル | `%APPDATA%\com.ytyng.development-starter\settings.json` |
| Launch at login | レジストリ `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` |
| VSCode | `%LOCALAPPDATA%\Programs\Microsoft VS Code Insiders\Code - Insiders.exe` → `...\Microsoft VS Code\Code.exe` → `%ProgramFiles%\Microsoft VS Code\Code.exe` の順に探す |
| Astragal | `%LOCALAPPDATA%\Astragal\astragal.exe`。無ければ PATH の `astragal` |
| Orca / Beckwell / Dagscape | PATH の `orca` / `beckwell` / `dagscape` を呼ぶ (入っていなければ失敗をスナックバーに出す) |
| Claude Desktop / ChatGPT (Codex) / GitHub | URL を OS に渡して開く (`claude://` / `codex://` は、そのアプリが入っていれば開く) |

Windows で無効な機能:

- VSCode で開いているプロジェクトのハイライト (`pgrep` / `lsof` が無い。`get_open_vscode_project_paths` は空を返す)
- Orca の Recent 順の先頭への移動 (`orca-recently` はシェルのスクリプト) と、Orca の前面化 (`open -a Orca`)
- フルスクリーンのアプリの上に出すこと・キー入力の見張り・角を丸く切り抜くこと (どれも NSPanel の機能。`panel.rs` は macOS だけでコンパイルする)

実装上の注意:

- 外部コマンドは `command()` で作る。GUI アプリからコンソールプログラム (git など) を呼ぶと、呼ぶたびにコンソールウインドウが出るので、
  `CREATE_NO_WINDOW` を付けている
- `/usr/local/bin/...` のような Unix の候補パスは Windows では使わない (`#[cfg(not(windows))]`)。Windows では現在のドライブ直下
  (`C:\usr\local\bin\...`) を指し、他のユーザーが実行ファイルを置ける場所になりうる。`find_command` も絶対パスでない候補を選ばない
- ホームディレクトリは `config::home_dir` で読む (Windows は `HOME` を持たず `USERPROFILE`)
- ビルド: `npx tauri build --bundles nsis` → `src-tauri/target/release/bundle/nsis/`。`/S` を付けて実行するとサイレントインストール
- GitHub Actions の `test` / `build` は macOS と Windows の両方で走る

## 技術的な注意点

### Tauri の同期コマンドはメインスレッドで実行される

`#[tauri::command]` の同期関数 (非 async) はメインスレッド (UI イベントループ) で
実行される。外部プロセス呼び出し (`pgrep` / `lsof` など) やその他のブロッキング処理を
同期コマンドで行うと、フロントエンドが `await` していなくても、その処理中は
ウインドウが固まる。ブロッキング処理を含むコマンドは `async fn` にした上で
`tauri::async_runtime::spawn_blocking` で専用スレッドに逃がすこと。

設定のコマンド (`set_hotkey` など) は例外で、同期コマンドのままにしている。保存するのは小さいローカルファイルで、
別スレッドへ逃がすと、メインスレッドで読み書きしているホットキーの登録状態 (`HotkeyState`) と競合する。

### Orca を開く処理

`orca` CLI は呼ぶたびに Electron / Node を起動するので、1 回 0.6〜1.5 秒かかる。CLI を順に 5〜6 回呼ぶと 4 秒ほどになる。
そこで macOS では、CLI が内部で使っているランタイムのソケットへ直接 RPC を送る (`orca_rpc.rs`)。1 回数 ms で返る。

- ソケットと認証トークンは `~/Library/Application Support/orca/orca-runtime.json` から読む (`ORCA_USER_DATA_PATH` があればその下)。
  ソケットのあるディレクトリが自分のものでない、または自分以外に何かの権限 (読み・書き・実行) がある時は、トークンを送らない。
  ソケットが `/tmp/.orca-daemon-<uid>/<hash>/` に移されている時は、CLI と同じく 2 段とも確かめる
- 1 行 1 JSON (`{id, authToken, method, params}`)。応答の前に `_keepalive` の行が来ることがある。1 リクエストごとに接続する
- 使う RPC: `repo.list` / `status.get` / `repo.add` / `terminal.list` / `terminal.focus` / `terminal.create` / `worktree.set` / `worktree.show`。
  CLI のサブコマンドとの対応は `Orca.app/Contents/Resources/app.asar.unpacked/out/cli` で確かめられる (`terminal switch` は `terminal.focus`)
- Recent 順の先頭への移動は `worktree.set` で `lastActivityAt` を今にする。Orca が知らない項目は黙って捨てられうるので、`worktree.show` で読み直して確かめる
- メタデータが読めない・ソケットを信用できない・`repo.list` に応答が無い時は、`orca open` で Orca を起動してもう一度試す。それでも RPC が使えなければ、CLI だけの手順で行う
- 応答があっても、`status.get` の `desktopWindowStatus` が `available` でなければ `orca open` を呼ぶ。macOS の Orca はウインドウを全部閉じても動き続け、
  その間は `terminal.focus` が失敗して、前のワークツリーが出る。`orca open` はウインドウを出させて、`available` になるまで待つ
- 途中の RPC が失敗したら、その段だけ CLI (`orca repo add` / `orca terminal ...` / `orca-recently`) でやり直す。RPC は公開された API ではなく、Orca の更新で変わりうるため。
  ただし `terminal.focus` / `terminal.create` は送った後の失敗でやり直すとターミナルが二重にできうるので、やり直さない
- Orca が起動していない時は Orca の起動を待つので速くならない
- 検証で `ORCA_USER_DATA_PATH` を変えない。`orca` CLI もこれを読むので、`orca open` がそのディレクトリを新しいプロファイルにして 2 つ目の Orca を起動する
- Windows は CLI だけで行う

### GUI 起動時の PATH には Homebrew が無い

Finder / Dock から起動した bundle アプリの PATH は `/usr/bin:/bin:/usr/sbin:/sbin` 程度で、
`/opt/homebrew/bin` や `/usr/local/bin` を含まない。外部 CLI はフルパスで呼ぶ (`find_command`)。
`#!/usr/bin/env python3` のスクリプトは macOS 同梱の古い Python 3.9 で動いてしまい、
`dict | None` などの新しい構文で落ちるため、子プロセスの PATH 先頭に Homebrew を足して呼ぶ。

### このアプリは close で終了せず hide される常駐型

メインウインドウの `CloseRequested` を `prevent_close` して `hide_main_window` で隠し、
ホットキー・トレイ・single-instance 起動・`RunEvent::Reopen` (起動中に `open -a` や Finder で開かれた時) で
再表示する常駐型。終了はトレイの Quit (Command+Q は確認を出す。「Command+Q asks before quitting」の節)。そのため Svelte の
`onMount` は初回しか走らない。再表示のたびに更新したい状態 (例: 起動中プロジェクトの
ハイライト) は `getCurrentWindow().onFocusChanged` でフォーカス取得時に取り直すこと。

ウインドウが隠れている間、WebKit は `setTimeout` を大きく間引く (10 秒のタイマーが
約 29 秒後に発火した)。時間で消す表示 (スナックバーなど) は、隠す時点で明示的に消すこと。

### メインウインドウは nonactivating の NSPanel

通常のウインドウは、キー入力を受け取るためにアプリをアクティブにする必要があり、他のアプリがフルスクリーンだと Space が切り替わる。
そこで起動時に `panel::convert` で、Tauri が作った NSWindow のクラスを NSPanel のサブクラスへ差し替える (Tauri は NSPanel を作れない)。
nonactivating のパネルはアプリをアクティブにせずにキー入力を受け取れ、フルスクリーンのアプリの上にも出る。隠せばキー入力は前のアプリへ戻る。

- 表示は `panel::show` (`orderFrontRegardless` + `makeKeyWindow` + WKWebView を first responder にする)、非表示は `panel::hide` (`orderOut`)。
  Tauri の `show` / `set_focus` / `hide` は使わない (`set_focus` はアプリをアクティブにする)
- Finder や `open -a` から開かれた時はアプリ自体がアクティブになっている。その時だけ、隠す時に `NSApp hide:` で前のアプリへ返し、
  次に表示する時に `unhideWithoutActivation` で戻す。設定ウインドウが開いている間は、一緒に隠れてしまうのでアプリごとは隠さない
- 差し替えると tao の TaoWindow のメソッドとデータ (`focusable`) は使われなくなる。Tauri の `set_focusable` は
  このデータを名前で引くので、差し替えた後に呼ぶと落ちる。メインウインドウには呼ばないこと
- NSPanel と NSWindow のインスタンスサイズが違う OS では差し替えない (`AppState.is_panel` が false)。その時は通常のウインドウとして
  `show` + `set_focus` / `hide` + `app.hide` で動く
- すべての Space で他のアプリより手前 (level 25) に出るので、フォーカスを失ったら隠す。隠すかどうかはフロントエンドが決める
  (`hideIfUnfocusedAndIdle`)。フォーカスを失った通知は遅れて届くことがあるので、`hide_window` は呼ばれた時点でフォーカスが無いことを確かめる
- 表示・非表示・ホットキーの登録は AppKit を使うのでメインスレッドで行う (`on_main_thread`)
- タイトルバーと traffic light は出さない (`tauri.conf.json` の `decorations: false`)。ウインドウは検索欄の周り
  (`data-tauri-drag-region`) をつかんで動かす。これには capability の `core:window:allow-start-dragging` が要る
- タイトルバーの無いウインドウは角が四角いので、`panel::convert` でウインドウを透明にし、中身のビューを角の丸いレイヤーで切り抜く。
  影は中身の形から作られるので、表示のたびに `invalidateShadow` で作り直す

### 表示中はキー入力がページに届く状態を保つ

`keep_keyboard` が表示ごとにスレッドを 1 つ動かす。どの表示の見張りかは `Showing` の番号で区別し、隠した後や出し直した後は何もしない。
何をするかは `showing::watch_step` (純粋関数) が決める。

- 表示の直後 (80ms 間隔で 5 回): パネルがキーウインドウなのに WebView が first responder でなければ、`panel::show` をやり直す。
  その状態ではキー入力がすべて捨てられる
- その後 (250ms 間隔): Siri の入力ウインドウ (`NSCampoLightweightUIHostWindow`) を見張り、出ていたら隠す。
  macOS 27 はこれをアプリ内に出すことがあり、出ている間はパネルが自分をキーウインドウだと答えていてもキー入力をすべて奪う
- パネルがキーウインドウでない時は、キー入力を取らない (Siri の入力ウインドウは隠すだけ)。ユーザーが他のアプリへ移った後かもしれず、
  取ればそのアプリから奪うことになる。フォーカスを失った通知より先に見張りが動くことがあるので、通知で見張りを止めるだけでは防げない。
  表示した時にキーウインドウになれなかった場合も取り直さない (ホットキーをもう一度押すか、ウインドウをクリックすれば使える)
- フォーカスを失ったら (`Focused(false)`) 見張りを止める

### Dock に出さない

bundle は `src-tauri/Info.plist` の `LSUIElement` で、起動時から Dock とアプリの切り替えに出ない (Tauri が自動でマージする)。
dev 実行には Info.plist が無いので、`setup` で `ActivationPolicy::Accessory` も設定している。

### 設定ウインドウ

設定ウインドウ (label `settings`、ルート `/settings`) は通常のウインドウで、トレイの Settings… で開く (`show_settings_window`)。
最初に開く時に作り、閉じる時は `CloseRequested` を `prevent_close` して隠し、次に開く時に使い回す。開くたびに作って破棄すると、
閉じたウインドウの実体が残り続けた。ページは残るので、開き直した時は `settings-shown` イベントで今の設定を読み直させる。

- 開く時は `set_focus` でアプリをアクティブにして前面に出す。開いている間も Dock には出さない。開いている間だけ Dock に出す
  (`ActivationPolicy` を `Regular` に切り替える) と、閉じた後も Dock の「最近使ったアプリ」に残ることがある。
  他のウインドウの後ろへ回った時は、もう一度トレイの Settings… を選べば前面に出る
- 閉じる時は、ウインドウを隠した後にアプリごと隠して (`app.hide`)、キー入力を前のアプリへ返す
- 開く時にメインウインドウを隠す。メインウインドウは他のウインドウより手前に出るので、出したままだと設定ウインドウに被さる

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
- The dialog is `tauri-plugin-dialog` (macOS-only dependency, `=2.4.2`, the last release for tauri 2.8; Cargo.lock
  keeps `tauri-plugin-fs` at 2.4.4 for the same reason. `cargo update` without care moves tauri to 2.10, see "依存関係").
  JavaScript does not call it, so it has no capability
- Linux `cargo check` does not compile this file; only the macOS CI does

### ホットキー

ホットキーは設定ウインドウで選ぶ (修飾キーのチェックボックス + キーのリスト + Apply)。キーを押して記録する方式にはしない。
フォーカスのある間に押したキーを何でも拾うので、意図しない組み合わせが登録される。
選ぶたびに反映すると途中の組み合わせが登録されるので、Apply を押した時だけ `set_hotkey` を呼ぶ。

選んだ組み合わせは `hotkey::to_text` で `ctrl+alt+space` 形式の文字列にして保存し、表示する時は `hotkey::combination` で戻す。
キーのリスト (`src/routes/settings/+page.svelte` の `KEYS`) の value は、`hotkey::combination` が返すキーの名前と同じにすること。

`tauri-plugin-global-shortcut` は、自分のロックを持ったままホットキーのハンドラーを呼び、登録・解除でも同じロックを取る。
ハンドラーはメインスレッドで呼ばれ、`on_main_thread` はその場で実行するので、ハンドラーから呼ばれる処理
(`toggle_main_window` とその先の表示・非表示) の中でホットキーを登録・解除すると固まる。そこでは `apply_hotkey` などを呼ばないこと。

### ウインドウはマウスカーソルのあるモニターに出す

`show_main_window` で表示する前に、ウインドウが別のモニターに属していれば (重なる面積が最も大きいモニターで判定)、
カーソルのあるモニターの作業領域の中央へ移す。作業領域より大きい軸は作業領域の大きさに詰める。
同じモニターに属していれば、ユーザーが置いた位置を保つ。ネイティブのフルスクリーン中は動かさない。
モニターとカーソルは Tauri の API ではなく AppKit (`NSScreen` / `NSEvent::mouseLocation`) から point で読み、`placement::place` で計算する。
Tauri の API はモニターごとに違う scale を掛けた値を返すうえ、tauri-runtime-wry 2.10 以前の macOS の `work_area` は y がメニューバーの分ずれているため。
移動も `NSWindow::setFrame:display:` で同期的に行う。Tauri の `set_position` は非同期で、直後の表示 / `unminimize` が元の位置で先に効くため。
`NSScreen` はメインスレッドでしか使えないので、`show_main_window` はメインスレッドから呼ぶ (single-instance のコールバックは `run_on_main_thread` で移している)。

### 機能ボタンのツールチップは自前で出す

行の機能ボタンには `title` ではなく `data-tooltip` を付ける。ネイティブの `title` は表示までの待ち時間があるため、
`+page.svelte` の document の `mouseover` で `data-tooltip` を持つ要素を拾い、`position: fixed` の吹き出しを即座に出している。
fixed にしているのは、リストのスクロール領域 (overflow) に切り取られないようにするため。
ボタン列は行の上端から上へ少しはみ出して置くが、先頭行だけはスクロール領域に切り取られるので行の内側に置く。

### 起動時に白い画面を出さない

メインウインドウは `tauri.conf.json` で `visible: false` / `backgroundColor` / `theme: Dark` にして作り、
Rust の `on_page_load` で初回の読み込み完了後に表示する (5 秒経っても表示できていなければ、もう一度表示を試みる)。
設定の Show the main window on launch が OFF なら、どちらも表示しない。
`app.html` の `<html>` / `<body>` にもインラインで背景色を書き、Tailwind の CSS が読み込まれる前から暗くする。

## コーディングルール

- Tauri2, Svelte5, Tailwind4 の使い方は、Context7 MCP サーバーを参照
- Rust コードは標準的な Rust スタイルに従う
- 空行のみの行は作成しない
- コメントは日本語で記述（ただし関西弁は使わない）
