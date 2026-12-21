#!/bin/sh
# Puts the signed and notarized .app into /Applications. A running instance is not stopped; the new version takes effect from the next launch.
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

# The build takes several minutes, so fail before building if there are no notarization credentials.
xcrun notarytool history --keychain-profile "$NOTARY_PROFILE" --output-format json >/dev/null
(
  # With APPLE_* set, tauri build also runs notarization itself, duplicating notarize-app.sh below.
  unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH
  APPLE_SIGNING_IDENTITY="$SIGN_IDENTITY" CARGO_TARGET_DIR="$PWD/src-tauri/target" \
    npm exec -- tauri build --bundles app --config '{"bundle":{"macOS":{"hardenedRuntime":true}}}'
)
bash scripts/notarize-app.sh "$bundle" "$NOTARY_PROFILE" "$SIGN_IDENTITY"

# Moving from a staging directory on the same volume avoids any moment where a half-copied .app is visible in /Applications.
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
