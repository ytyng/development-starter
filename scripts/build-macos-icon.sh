#!/bin/sh
# Builds the macOS icons (icon.icns, Assets.car, IconInfo.plist) from the sources in src-tauri/icons/source.
# Usage: ICON_SKILL=/path/to/app-icon-sizing scripts/build-macos-icon.sh [verify]
set -eu

cd "$(dirname "$0")/.."
: "${ICON_SKILL:?Set ICON_SKILL to the folder of the app-icon-sizing skill.}"
source_dir=src-tauri/icons/source
work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM
iconset="$work_dir/AppIcon.iconset"
mkdir "$iconset"

render() {
  rsvg-convert -w "$2" -h "$2" -o "$iconset/$3" "$1"
}
# The 16pt / 32pt @1x images are used by the small lists on non-Retina screens (System Settings, "Open With").
# Unless the source has no transparent margin, the icon looks smaller than other apps'.
# Only the outermost 1px is slightly translucent (the background of app-icon-small.svg), and the inside is opaque.
# When it was opaque up to the edge, macOS 27 added a light frame to these two sizes.
for px in 16 32; do
  inset=$((1024 / px))
  core="<rect x=\"$inset\" y=\"$inset\" width=\"$((1024 - 2 * inset))\" height=\"$((1024 - 2 * inset))\" rx=\"$((205 - inset))\" fill=\"#4a6b5a\"/>"
  sed "s|<!-- opaque-core -->|$core|" "$source_dir/app-icon-small.svg" > "$iconset/small.svg"
  render "$iconset/small.svg" "$px" "icon_${px}x${px}.png"
done
rm "$iconset/small.svg"
# The large sizes shrink the original image (icon-creator's sRGB PNG) as is.
large() {
  sips -s format png -z "$1" "$1" "$source_dir/mac-large.png" --out "$iconset/$2" >/dev/null
}
for pt in 16 32 128 256 512; do
  large $((pt * 2)) "icon_${pt}x${pt}@2x.png"
done
for pt in 128 256 512; do
  large "$pt" "icon_${pt}x${pt}.png"
done

# rsvg-convert's PNGs have no color space, and sips adds gAMA / cHRM. The generator requires an sRGB chunk, and
# if gAMA remains, some decoders (1Password) draw the background lighter.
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
