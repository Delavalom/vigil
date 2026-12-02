#!/usr/bin/env bash
# Builds Vigil.app, the DMG people download, and the signed update bundle the
# app's updater reads from GitHub Releases.
#
#   scripts/release.sh                     # Developer ID + notarize (the real thing)
#   scripts/release.sh --publish           # same, then publish GitHub release v<version>
#   scripts/release.sh --adhoc --publish   # no Apple certificate: ad-hoc signed,
#                                          # published as a pre-release
#   scripts/release.sh --dev               # Apple Development cert, no notarizing:
#                                          # checks the hardened runtime locally
#
# Developer ID needs a "Developer ID Application" certificate in the keychain
# (Xcode → Settings → Accounts → Manage Certificates → + → Developer ID
# Application; only the Account Holder can make one). Notarizes with the App
# Store Connect API key that `asc` uses (~/.asc/config.json). Update bundles are
# signed with ~/.config/vigil/updater.key (keep a backup: without it, installed
# copies can't take updates). Nothing secret is printed.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
MODE=release
PUBLISH=0
for arg in "$@"; do
  case $arg in
    --dev) MODE=dev ;;
    --adhoc) MODE=adhoc ;;
    --publish) PUBLISH=1 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done
[[ $MODE == dev && $PUBLISH == 1 ]] && { echo "--dev builds are not published" >&2; exit 2; }

REPO=Delavalom/vigil
VERSION=$(python3 -I -c 'import json; print(json.load(open("app/src-tauri/tauri.conf.json"))["version"])')
TAG=v$VERSION
UPDATER_KEY=${VIGIL_UPDATER_KEY:-$HOME/.config/vigil/updater.key}
[[ -f $UPDATER_KEY ]] || { echo "Missing updater key at $UPDATER_KEY" >&2; exit 1; }

pick_identity() {
  security find-identity -v -p codesigning | sed -n "s/.*\"\\($1[^\"]*\\)\"/\\1/p" | head -1
}

case $MODE in
  dev) IDENTITY=$(pick_identity "Apple Development") ;;
  adhoc) IDENTITY=- ;;
  release) IDENTITY=$(pick_identity "Developer ID Application") ;;
esac
if [[ -z $IDENTITY ]]; then
  echo "No signing certificate found for mode '$MODE'." >&2
  echo "Make a Developer ID Application certificate in Xcode → Settings → Accounts → Manage Certificates," >&2
  echo "or publish without one: scripts/release.sh --adhoc --publish" >&2
  exit 1
fi
echo "Vigil $VERSION, signing as: $IDENTITY"

if [[ $PUBLISH == 1 ]] && gh release view "$TAG" -R "$REPO" >/dev/null 2>&1; then
  echo "Release $TAG already exists. Bump the version in tauri.conf.json first." >&2
  exit 1
fi

# The helper ships inside the app and is signed with it.
cargo build --release -p vigil-helper
cp target/release/vigil-helper app/src-tauri/binaries/vigil-helper-aarch64-apple-darwin

export APPLE_SIGNING_IDENTITY=$IDENTITY
export TAURI_SIGNING_PRIVATE_KEY=$UPDATER_KEY
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}
if [[ $MODE == release ]]; then
  eval "$(python3 -I -c '
import json, os, shlex
c = json.load(open(os.path.expanduser("~/.asc/config.json")))
print("export APPLE_API_KEY=" + shlex.quote(c["key_id"]))
print("export APPLE_API_ISSUER=" + shlex.quote(c["issuer_id"]))
print("export APPLE_API_KEY_PATH=" + shlex.quote(os.path.expanduser(c["private_key_path"])))
')"
fi

rm -rf target/release/bundle/macos target/release/bundle/dmg
(cd app && pnpm install --frozen-lockfile && pnpm tauri build --bundles app,dmg)

BUNDLE=$ROOT/target/release/bundle
APP=$BUNDLE/macos/Vigil.app
TARBALL=$BUNDLE/macos/Vigil.app.tar.gz
DMG=$(ls -t "$BUNDLE"/dmg/*.dmg | head -1)

echo "Checking signatures…"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --verbose=2 "$APP" 2>&1 | grep -E "^(Authority|TeamIdentifier|Runtime Version|flags)" || true
codesign -d --verbose=2 "$APP/Contents/MacOS/vigil-helper" 2>&1 | grep -E "^(Authority|flags)" || true

if [[ $MODE == release ]]; then
  # Tauri notarizes and staples the app; the DMG around it is notarized too.
  codesign --force --sign "$IDENTITY" --timestamp "$DMG"
  xcrun notarytool submit "$DMG" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER" --wait
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$APP"
  spctl --assess --type execute --verbose=2 "$APP"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
fi

[[ -f $TARBALL && -f $TARBALL.sig ]] || { echo "Update bundle missing (createUpdaterArtifacts)" >&2; exit 1; }

# GitHub turns spaces in asset names into dots; keep names plain.
OUT=$BUNDLE/release-$VERSION
rm -rf "$OUT" && mkdir -p "$OUT"
cp "$DMG" "$OUT/Vigil-$VERSION.dmg"
cp "$TARBALL" "$OUT/Vigil.app.tar.gz"

# Release notes: this version's section of CHANGELOG.md.
awk -v v="$VERSION" '
  $0 ~ "^## " { if (on) exit; on = ($2 == v) ; next }
  on { print }
' CHANGELOG.md > "$OUT/notes.md"
[[ -s $OUT/notes.md ]] || echo "Vigil $VERSION" > "$OUT/notes.md"

VERSION=$VERSION TAG=$TAG REPO=$REPO SIG="$TARBALL.sig" OUT=$OUT python3 -I -c '
import json, os, datetime
e = os.environ
repo, tag = e["REPO"], e["TAG"]
url = f"https://github.com/{repo}/releases/download/{tag}/Vigil.app.tar.gz"
entry = {"signature": open(e["SIG"]).read().strip(), "url": url}
doc = {
  "version": e["VERSION"],
  "notes": open(os.path.join(e["OUT"], "notes.md")).read().strip(),
  "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
  "platforms": {"darwin-aarch64": entry, "darwin-aarch64-app": entry},
}
json.dump(doc, open(os.path.join(e["OUT"], "latest.json"), "w"), indent=2)
'

echo
echo "App: $APP"
echo "Release files: $OUT"
ls -la "$OUT"

if [[ $PUBLISH == 1 ]]; then
  FLAGS=()
  # Pre-releases are skipped by releases/latest, so ad-hoc builds never reach
  # the updater; a later Developer ID release does.
  [[ $MODE == adhoc ]] && FLAGS+=(--prerelease)
  gh release create "$TAG" -R "$REPO" --title "Vigil $VERSION" --notes-file "$OUT/notes.md" ${FLAGS[@]+"${FLAGS[@]}"} \
    "$OUT/Vigil-$VERSION.dmg" "$OUT/Vigil.app.tar.gz" "$OUT/latest.json"
  echo "Published: https://github.com/$REPO/releases/tag/$TAG"
fi
