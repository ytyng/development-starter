#!/bin/sh
# 署名・公証した .app を /Applications に入れる。常駐中のアプリは止めず、次回起動から新版になる。
set -eu

cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo "macOS is required." >&2; exit 1; }
SIGN_IDENTITY="${SIGN_IDENTITY:-Developer ID Application: Cyberneura K.K. (2YN5TLNQ9J)}"
NOTARY_PROFILE="${NOTARY_PROFILE:-cyberneura-notary}"
DEST_DIR="${DEST_DIR:-/Applications}"
DEST_DIR="$(cd "$DEST_DIR" && pwd -P)"
product_name="$(node -p "require('./src-tauri/tauri.conf.json').productName")"
bundle="$PWD/src-tauri/target/release/bundle/macos/${product_name}.app"
dest="$DEST_DIR/${product_name}.app"
[ "$bundle" != "$dest" ] || { echo "Build and installation directories must differ." >&2; exit 1; }

# ビルドに数分かかるので、公証の認証情報が無いならビルド前に落とす。
xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" --output-format json >/dev/null
(
  # APPLE_* があると tauri build 自身も公証を走らせ、下の notarize-app.sh と二重になる。
  unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
  APPLE_SIGNING_IDENTITY="$SIGN_IDENTITY" CARGO_TARGET_DIR="$PWD/src-tauri/target" \
    npm exec -- tauri build --bundles app --config '{"bundle":{"macOS":{"hardenedRuntime":true}}}'
)
bash scripts/notarize-app.sh "$bundle" "$NOTARY_PROFILE" "$SIGN_IDENTITY"

# 同じボリューム内の staging から mv することで、/Applications に中途半端な .app が見える瞬間を作らない。
staging="$(mktemp -d "$DEST_DIR/.notarized-deploy.XXXXXX")"
cleanup() {
  if [ ! -e "$dest" ] && [ ! -L "$dest" ] && [ -e "$staging/previous.app" ]; then
    if ! mv "$staging/previous.app" "$dest"; then
      echo "Restore the previous app from $staging/previous.app." >&2
      return
    fi
  fi
  rm -rf "$staging"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
ditto "$bundle" "$staging/$product_name.app"
codesign --verify --deep --strict "$staging/$product_name.app"
xcrun stapler validate "$staging/$product_name.app"
if [ -e "$dest" ] || [ -L "$dest" ]; then mv "$dest" "$staging/previous.app"; fi
mv "$staging/$product_name.app" "$dest"
rm -rf "$bundle"
echo "Installed notarized app: $dest"
echo "The running $product_name keeps the old version until you quit and relaunch it."
