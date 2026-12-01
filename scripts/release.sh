#!/usr/bin/env bash
# Builds a signed, notarized Vigil.app and Vigil.dmg.
#
#   scripts/release.sh                 # Developer ID + notarize (the real thing)
#   scripts/release.sh --dev           # sign with the Apple Development cert, no
#                                      # notarizing: checks the hardened runtime
#
# Needs a "Developer ID Application" certificate in the keychain (Xcode →
# Settings → Accounts → Manage Certificates → + → Developer ID Application;
# only the Account Holder can make one). Notarizes with the App Store Connect
# API key that `asc` uses (~/.asc/config.json); nothing secret is printed.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
MODE=${1:-release}

pick_identity() {
  security find-identity -v -p codesigning | sed -n "s/.*\"\\($1[^\"]*\\)\"/\\1/p" | head -1
}

if [[ $MODE == --dev ]]; then
  IDENTITY=$(pick_identity "Apple Development")
else
  IDENTITY=$(pick_identity "Developer ID Application")
fi
if [[ -z $IDENTITY ]]; then
  echo "No signing certificate found for mode '$MODE'." >&2
  echo "Make a Developer ID Application certificate in Xcode → Settings → Accounts → Manage Certificates." >&2
  exit 1
fi
echo "Signing as: $IDENTITY"

# The helper ships inside the app and is signed with it.
cargo build --release -p vigil-helper
cp target/release/vigil-helper app/src-tauri/binaries/vigil-helper-aarch64-apple-darwin

export APPLE_SIGNING_IDENTITY=$IDENTITY
if [[ $MODE != --dev ]]; then
  eval "$(python3 -I -c '
import json, os, shlex
c = json.load(open(os.path.expanduser("~/.asc/config.json")))
print("export APPLE_API_KEY=" + shlex.quote(c["key_id"]))
print("export APPLE_API_ISSUER=" + shlex.quote(c["issuer_id"]))
print("export APPLE_API_KEY_PATH=" + shlex.quote(os.path.expanduser(c["private_key_path"])))
')"
fi

(cd app && pnpm install --frozen-lockfile && pnpm tauri build --bundles app,dmg)

APP=$ROOT/target/release/bundle/macos/Vigil.app
DMG=$(ls -t "$ROOT"/target/release/bundle/dmg/*.dmg | head -1)

echo "Checking signatures…"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --verbose=2 "$APP" 2>&1 | grep -E "^(Authority|TeamIdentifier|Runtime Version|flags)" || true
codesign -d --verbose=2 "$APP/Contents/MacOS/vigil-helper" 2>&1 | grep -E "^(Authority|flags)" || true

if [[ $MODE != --dev ]]; then
  # Tauri notarizes and staples the app; the DMG around it is notarized too.
  codesign --force --sign "$IDENTITY" --timestamp "$DMG"
  xcrun notarytool submit "$DMG" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$APP"
  spctl --assess --type execute --verbose=2 "$APP"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
fi

echo
echo "App: $APP"
echo "DMG: $DMG"
