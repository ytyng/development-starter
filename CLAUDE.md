
# development-starter プロジェクト詳細

## 概要

${HOME}/workspace 内のプロジェクトを素早く開くためのランチャー Tauri アプリケーション。VSCode や iTerm での開発環境起動、GitHub ページアクセスをキーボードショートカットで高速実行可能。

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
│   │   ├── Help.svelte    # ヘルプコンポーネント
│   │   └── TextCard.svelte # テキストカードコンポーネント
│   └── app.html
├── src-tauri/              # Tauri バックエンド
│   ├── src/
│   │   ├── lib.rs         # メインロジック
│   │   └── main.rs        # エントリーポイント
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

1024x1024 基準画像から sips でリサイズして各サイズを生成し、iconutil で .icns ファイルを作成。

### 主要機能

- **プロジェクト検索**: インクリメンタル検索でプロジェクトを素早く絞り込み
- **アプリケーション起動**: Orca / VSCode / Beckwell / Claude Desktop / ChatGPT (Codex) / Astragal / Dagscape を選択プロジェクトで起動
- **GitHub 連携**: プロジェクトの GitHub ページ・PR ページを開く
- **キーボード操作**: 全機能をキーボードショートカットで実行可能

#### キーボードショートカット

- `↑↓` / `Ctrl+N` `Ctrl+P`: プロジェクト選択移動
- `Enter`: Orca で開く (git リポジトリでなければ VSCode)
- `Shift+Enter`: VSCode で開く
- `Option+Enter`: Beckwell で開く
- `Ctrl+O`: Orca / `Ctrl+V`: VSCode / `Ctrl+B`: Beckwell / `Ctrl+A`: Astragal / `Ctrl+D`: Dagscape
- `Ctrl+C`: Claude Desktop / `Ctrl+G`: ChatGPT (Codex)
- `Ctrl+H`: GitHub ページ / `Ctrl+R`: GitHub Pull Requests ページ
- `Esc`: アプリを隠す

#### アクション実行時の挙動

プロジェクトに対するアクション (アプリ起動・GitHub ページ・パスのコピー) は、キーボード・行クリック・行右下のボタンのどれから実行しても `runAction` を通り、同じ挙動になる。

- 実行中は対象の行を暗くしてスピナーを表示し、他のアクションを受け付けない
- 成功したらウインドウを隠し、検索を解除する
- 失敗したらウインドウを隠さず、行の表示をすぐに戻し、失敗理由を画面下部のスナックバーに 8 秒間表示する
- 10 秒経っても終わらなければ、行の表示を戻して他のアクションを受け付ける (処理は継続し、後から成功すればウインドウを隠す)
- 10 秒を超えたアクションは、その後に別のアクションが始まっていたら、完了しても画面に何もしない

### Tauri コマンド

- `get_projects`: ワークスペースフォルダをスキャンしてプロジェクト一覧を取得
- `open_vscode`: VSCode でプロジェクトを開く
- `open_orca`: Orca でプロジェクトを開く (未登録なら `orca repo add` で登録し、ワークツリーをアクティブにして `~/home-files/bin/orca-recently` で Recent 順の先頭に移動する)
- `open_beckwell`: `beckwell <dir>` でそのディレクトリのチャットタブを開く
- `open_claude_desktop`: `claude://code/new?folder=<dir>` を開く
- `open_codex`: `codex://threads/new?path=<dir>` を開く (ChatGPT.app が codex:// を持つ)
- `open_astragal`: `astragal --working-directory <dir>` で新しいタブを開く
- `open_dagscape`: `dagscape <dir>` でそのリポジトリの新しいウインドウを開く (git リポジトリのみ。`dagscape` コマンドが無ければ `open -n -a Dagscape --args <dir>`)
- `open_github`: GitHub プロジェクトページを開く
- `open_github_prs`: GitHub Pull Requests ページを開く

## 依存関係

### Rust (src-tauri/Cargo.toml)

```toml
[dependencies]
tauri = { version = "2", features = [] }
tauri-plugin-opener = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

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

現在はテストスクリプトは削除済み。手動テストでアプリケーション動作確認を実施。

## 技術的な注意点

### Tauri の同期コマンドはメインスレッドで実行される

`#[tauri::command]` の同期関数 (非 async) はメインスレッド (UI イベントループ) で
実行される。外部プロセス呼び出し (`pgrep` / `lsof` など) やその他のブロッキング処理を
同期コマンドで行うと、フロントエンドが `await` していなくても、その処理中は
ウインドウが固まる。ブロッキング処理を含むコマンドは `async fn` にした上で
`tauri::async_runtime::spawn_blocking` で専用スレッドに逃がすこと。

### GUI 起動時の PATH には Homebrew が無い

Finder / Dock から起動した bundle アプリの PATH は `/usr/bin:/bin:/usr/sbin:/sbin` 程度で、
`/opt/homebrew/bin` や `/usr/local/bin` を含まない。外部 CLI はフルパスで呼ぶ (`find_command`)。
`#!/usr/bin/env python3` のスクリプトは macOS 同梱の古い Python 3.9 で動いてしまい、
`dict | None` などの新しい構文で落ちるため、子プロセスの PATH 先頭に Homebrew を足して呼ぶ。

### このアプリは close で終了せず hide される常駐型

メインウインドウの `CloseRequested` を `prevent_close` してアプリを `hide` し、
dock クリックや single-instance 起動で再表示する常駐型。そのため Svelte の
`onMount` は初回しか走らない。再表示のたびに更新したい状態 (例: 起動中プロジェクトの
ハイライト) は `getCurrentWindow().onFocusChanged` でフォーカス取得時に取り直すこと。

ウインドウが隠れている間、WebKit は `setTimeout` を大きく間引く (10 秒のタイマーが
約 29 秒後に発火した)。時間で消す表示 (スナックバーなど) は、隠す時点で明示的に消すこと。

### ウインドウはマウスカーソルのあるモニターに出す

`show_main_window` で表示する前に、ウインドウが別のモニターに属していれば (重なる面積が最も大きいモニターで判定)、
カーソルのあるモニターの作業領域の中央へ移す。作業領域より大きい軸は作業領域の大きさに詰める。
同じモニターに属していれば、ユーザーが置いた位置を保つ。ネイティブのフルスクリーン中は動かさない。
モニターとカーソルは Tauri の API ではなく AppKit (`NSScreen` / `NSEvent::mouseLocation`) から point で読み、`placement::place` で計算する。
Tauri の API はモニターごとに違う scale を掛けた値を返すうえ、tauri-runtime-wry 2.10 以前の macOS の `work_area` は y がメニューバーの分ずれているため。
移動も `NSWindow::setFrame:display:` で同期的に行う。Tauri の `set_position` は非同期で、直後の `show` / `unminimize` が元の位置で先に効くため。
`NSScreen` はメインスレッドでしか使えないので、`show_main_window` はメインスレッドから呼ぶ (single-instance のコールバックは `run_on_main_thread` で移している)。

### 機能ボタンのツールチップは自前で出す

行の機能ボタンには `title` ではなく `data-tooltip` を付ける。ネイティブの `title` は表示までの待ち時間があるため、
`+page.svelte` の document の `mouseover` で `data-tooltip` を持つ要素を拾い、`position: fixed` の吹き出しを即座に出している。
fixed にしているのは、リストのスクロール領域 (overflow) に切り取られないようにするため。
ボタン列は行の上端から上へ少しはみ出して置くが、先頭行だけはスクロール領域に切り取られるので行の内側に置く。

### 起動時に白い画面を出さない

メインウインドウは `tauri.conf.json` で `visible: false` / `backgroundColor` / `theme: Dark` にして作り、
Rust の `on_page_load` で初回の読み込み完了後に `show` する (5 秒経っても表示できていなければ、もう一度表示を試みる)。
`app.html` の `<html>` / `<body>` にもインラインで背景色を書き、Tailwind の CSS が読み込まれる前から暗くする。

## コーディングルール

- Tauri2, Svelte5, Tailwind4 の使い方は、Context7 MCP サーバーを参照
- Rust コードは標準的な Rust スタイルに従う
- 空行のみの行は作成しない
- コメントは日本語で記述（ただし関西弁は使わない）
