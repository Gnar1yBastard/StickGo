#!/bin/bash
# Builds the app and packs it into the installer "dist/StickGo-<version>.dmg",
# then checks the image. Needs what scripts/build-app.sh needs, and dmgbuild:
#
#   scripts/build-dmg.sh
#
# dmgbuild is taken from $DMGBUILD, then from PATH, then from build-deps/dmgbuild
# (a link of your own, ignored by git).
set -euo pipefail

APP_NAME="StickGo"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DMG_DIR="$ROOT/scripts/dmg"
APP="$ROOT/dist/$APP_NAME.app"

die() { echo "error: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }

# Look for the tool first: the app takes minutes to build.
if [ -n "${DMGBUILD:-}" ]; then
    TOOL="$(command -v "$DMGBUILD" || true)"
    [ -n "$TOOL" ] || die "DMGBUILD=$DMGBUILD is not an executable"
else
    TOOL="$(command -v dmgbuild || true)"
    FALLBACK="$ROOT/build-deps/dmgbuild"
    if [ -z "$TOOL" ] && [ -x "$FALLBACK" ]; then TOOL="$FALLBACK"; fi
fi
[ -n "$TOOL" ] || die "dmgbuild is not installed. Install it into a virtual environment:
    python3 -m venv ~/.venvs/dmgbuild
    ~/.venvs/dmgbuild/bin/pip install dmgbuild
then run:  DMGBUILD=~/.venvs/dmgbuild/bin/dmgbuild scripts/build-dmg.sh
(or: pipx install dmgbuild)"
for file in "$DMG_DIR/dmg-settings.py" "$DMG_DIR/background.png" "$DMG_DIR/background@2x.png"; do
    [ -f "$file" ] || die "$file is missing"
done

"$ROOT/scripts/build-app.sh"

VERSION="$(awk -F'"' '/^\[/{s=$0} s=="[workspace.package]" && /^version *=/{print $2; exit}' "$ROOT/Cargo.toml")"
[ -n "$VERSION" ] || die "no version in [workspace.package] of Cargo.toml"
DMG="$ROOT/dist/$APP_NAME-$VERSION.dmg"

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/sticker-dmg.XXXXXX")"
MOUNT="$STAGE/mount"
MOUNTED=
cleanup() {
    if [ -n "$MOUNTED" ]; then
        hdiutil detach -quiet "$MOUNT" || hdiutil detach -quiet -force "$MOUNT" || return 0
    fi
    rm -rf "$STAGE"
}
trap cleanup EXIT

step "Packing $APP_NAME-$VERSION.dmg"
# Do not leave __pycache__ behind in the tool's environment.
PYTHONDONTWRITEBYTECODE=1 "$TOOL" -s "$DMG_DIR/dmg-settings.py" \
    -D app="$APP" -D background="$DMG_DIR/background.png" \
    "$APP_NAME" "$STAGE/image.dmg"

step "Checking the image"
hdiutil verify -quiet "$STAGE/image.dmg"
mkdir "$MOUNT"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$MOUNT" "$STAGE/image.dmg"
MOUNTED=1
[ "$(readlink "$MOUNT/Applications")" = /Applications ] || die "no link to /Applications in the image"
[ -f "$MOUNT/.DS_Store" ] || die "the window layout (.DS_Store) is missing from the image"
codesign --verify --deep --strict "$MOUNT/$APP_NAME.app"
INSIDE="$(plutil -extract CFBundleShortVersionString raw "$MOUNT/$APP_NAME.app/Contents/Info.plist")"
[ "$INSIDE" = "$VERSION" ] || die "the app in the image is version $INSIDE, expected $VERSION"
hdiutil detach -quiet "$MOUNT"
MOUNTED=

mv -f "$STAGE/image.dmg" "$DMG"

step "Done"
echo "$DMG"
du -h "$DMG"
