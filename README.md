# development-starter

このアプリは、${HOME}/workspace 内のプロジェクトを素早く開くためのランチャーアプリです。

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
