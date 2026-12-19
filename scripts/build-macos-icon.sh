#!/bin/sh
# src-tauri/icons/source の素材から macOS のアイコン (icon.icns, Assets.car, IconInfo.plist) を作る。
# 使い方: ICON_SKILL=/path/to/app-icon-sizing scripts/build-macos-icon.sh [verify]
set -eu

cd "$(dirname "$0")/.."
: "${ICON_SKILL:?ICON_SKILL に app-icon-sizing スキルのフォルダーを指定する。}"
source_dir=src-tauri/icons/source
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM
iconset="$work_dir/AppIcon.iconset"
mkdir "$iconset"

render() {
  rsvg-convert -w "$2" -h "$2" -o "$iconset/$3" "$1"
}
# 16pt / 32pt の @1x は、非 Retina の画面の小さい一覧 (システム設定・「このアプリケーションで開く」) が使う。
# 透明な余白の無い素材にしないと、他のアプリより小さく見える。
# 最外周の 1px だけ少し透けさせ (app-icon-small.svg の背景)、内側を不透明にする。
# 縁まで不透明だと、macOS 27 はこの 2 つの大きさに明るい枠を付けた。
for px in 16 32; do
  inset=$((1024 / px))
  core="<rect x=\"$inset\" y=\"$inset\" width=\"$((1024 - 2 * inset))\" height=\"$((1024 - 2 * inset))\" rx=\"$((205 - inset))\" fill=\"#4a6b5a\"/>"
  sed "s|<!-- opaque-core -->|$core|" "$source_dir/app-icon-small.svg" > "$iconset/small.svg"
  render "$iconset/small.svg" "$px" "icon_${px}x${px}.png"
done
rm "$iconset/small.svg"
# 大きいサイズは元の画像 (icon-creator の sRGB の PNG) をそのまま縮める。
large() {
  sips -s format png -z "$1" "$1" "$source_dir/mac-large.png" --out "$iconset/$2" >/dev/null
}
for pt in 16 32 128 256 512; do
  large $((pt * 2)) "icon_${pt}x${pt}@2x.png"
done
for pt in 128 256 512; do
  large "$pt" "icon_${pt}x${pt}.png"
done

# rsvg-convert の PNG は色空間の指定が無く、sips は gAMA / cHRM を付ける。生成ツールは sRGB チャンクを要求し、
# gAMA が残ると一部のデコーダー (1Password) が背景を明るく描く。
python3 - "$iconset" <<'PY'
import pathlib, struct, sys, zlib

SIGNATURE = b"\x89PNG\r\n\x1a\n"
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.png")):
    data = path.read_bytes()
    assert data[:8] == SIGNATURE, path
    out, offset = [SIGNATURE], 8
    while offset < len(data):
        (length,) = struct.unpack(">I", data[offset:offset + 4])
        kind = data[offset + 4:offset + 8]
        chunk = data[offset:offset + 12 + length]
        offset += 12 + length
        if kind in (b"sRGB", b"gAMA", b"iCCP", b"cHRM"):
            continue
        out.append(chunk)
        if kind == b"IHDR":
            body = b"sRGB\x00"
            out.append(struct.pack(">I", 1) + body + struct.pack(">I", zlib.crc32(body)))
    path.write_bytes(b"".join(out))
PY

swift "$ICON_SKILL/scripts/macos-icon.swift" "${1:-build}" "$iconset" src-tauri/icons AppIcon
