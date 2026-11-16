#!/bin/bash
# Keychain に保存した notarytool の認証情報で、署名済みの .app を公証して staple する。
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "Usage: bash scripts/notarize-app.sh <app-path> <keychain-profile> <sign-identity>" >&2
  exit 2
fi

APP=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
PROFILE=$2
IDENTITY=$3
# Developer ID 証明書の名前は末尾が "(TEAMID)" になる。
TEAM_ID=$(printf '%s' "$IDENTITY" | sed -n 's/.*(\([A-Z0-9]\{10\}\))$/\1/p')
# identity は下の requirement 文字列に埋め込むので、引用符とバックスラッシュを通さない。
[[ "$IDENTITY" == 'Developer ID Application: '* && -n "$TEAM_ID" && "$IDENTITY" != *[\"\\]* ]] || {
  echo "Sign identity must be 'Developer ID Application: <name> (<TEAMID>)': $IDENTITY" >&2
  exit 2
}
[ -d "$APP/Contents" ] || { echo "App bundle not found: $APP" >&2; exit 1; }
# codesign -dv の出力にはパスが改行ごと入るので、それを解析すると偽の Authority= 行を掴みうる。
# 証明書の照合は codesign 自身に requirement として評価させる。OID は Developer ID CA と Developer ID Application。
REQUIREMENT="anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists"
REQUIREMENT+=" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
REQUIREMENT+=" and certificate leaf[subject.OU] = \"$TEAM_ID\" and certificate leaf[subject.CN] = \"$IDENTITY\""
codesign --verify --strict -R="$REQUIREMENT" "$APP" || {
  echo "The app is not signed by '$IDENTITY'." >&2
  exit 1
}
# hardened runtime が無いと公証の待ち時間を使った後で Invalid になるので、先に落とす。
# flags は "(hard,kill,runtime)" のように複数並ぶことがある。
FLAGS=$(codesign -dv --verbose=4 "$APP" 2>&1 | sed -n 's/^CodeDirectory .*flags=0x[0-9a-f]*(\([^)]*\)).*/\1/p')
[[ ",$FLAGS," == *,runtime,* ]] || {
  echo "Hardened runtime is required." >&2
  exit 1
}

WORK=$(mktemp -d "${TMPDIR:-/tmp}/notarize.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
ditto -c -k --keepParent "$APP" "$WORK/app.zip"
SUBMIT_STATUS=0
xcrun notarytool submit "$WORK/app.zip" --keychain-profile "$PROFILE" \
  --wait --output-format json > "$WORK/result.json" || SUBMIT_STATUS=$?
cat "$WORK/result.json"
if [ "$SUBMIT_STATUS" -ne 0 ] || ! python3 -c \
  'import json,sys; sys.exit(json.load(open(sys.argv[1])).get("status") != "Accepted")' \
  "$WORK/result.json"; then
  echo "Notarization did not complete successfully; the app was not stapled." >&2
  exit 1
fi
xcrun stapler staple "$APP"
xcrun stapler validate "$APP"
spctl --assess --type execute --verbose=2 "$APP"
