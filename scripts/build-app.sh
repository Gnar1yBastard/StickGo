#!/bin/bash
# Builds the app and assembles "dist/StickGo.app", ad-hoc signed.
# Needs vendor/ffmpeg (run scripts/build-ffmpeg.sh first).
#
#   scripts/build-app.sh
#
# CARGO_TARGET_DIR is honoured (default: target, relative to the project).
set -euo pipefail

APP_NAME="StickGo"
BUNDLE_ID=com.gnar1ybastard.stickgo
COPYRIGHT="© 2026 Gnar1yBastard"
MACOS_TARGET=12.0

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FFMPEG_DIR="$ROOT/vendor/ffmpeg"
ICON="$ROOT/assets/icon.icns"
APP="$ROOT/dist/$APP_NAME.app"

die() { echo "error: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }
# Without the public key the built app never looks for updates: see scripts/make-update.py.
KEY_SOURCE="$ROOT/crates/app/src/update/manifest.rs"
warn_without_update_key() {
    grep -q '^pub const PUBLIC_KEY: &str = "[0-9a-fA-F]\{64\}";' "$KEY_SOURCE" && return 0
    printf '\n\033[1;31m%s\n%s\n%s\n%s\033[0m\n' \
        "!!! ВНИМАНИЕ: в этой сборке НЕТ КЛЮЧА ОБНОВЛЕНИЙ." \
        "!!! Она никогда не будет обновляться сама. Не выпускайте её." \
        "!!! python3 scripts/make-update.py --init-key, затем впишите открытый ключ" \
        "!!! в crates/app/src/update/manifest.rs" >&2
}

for file in "$FFMPEG_DIR/bin/ffmpeg" "$FFMPEG_DIR/bin/ffprobe" "$FFMPEG_DIR/licenses/SOURCES.txt"; do
    [ -f "$file" ] || die "$file is missing: run scripts/build-ffmpeg.sh first"
done
[ -f "$ICON" ] || die "$ICON is missing: run scripts/make-icon.sh"

warn_without_update_key

step "cargo build"
cd "$ROOT"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
export MACOSX_DEPLOYMENT_TARGET="$MACOS_TARGET"

# Panic messages keep the source paths of dependencies: remap them so the binary
# does not carry this machine's folders. CARGO_ENCODED_RUSTFLAGS separates flags
# with 0x1f, so spaces in paths survive. rustc applies the last matching prefix,
# hence the most specific one goes last.
CARGO_DIR="${CARGO_HOME:-$HOME/.cargo}"
SEP=$'\x1f'
FLAGS="${CARGO_ENCODED_RUSTFLAGS:-}"
if [ -z "$FLAGS" ] && [ -n "${RUSTFLAGS:-}" ]; then
    read -r -a words <<<"$RUSTFLAGS"
    FLAGS="$(IFS="$SEP"; echo "${words[*]}")"
fi
for map in "$HOME=/home" "$CARGO_DIR=/cargo" "$ROOT=/stickgo"; do
    FLAGS="${FLAGS:+$FLAGS$SEP}--remap-path-prefix=$map"
done
export CARGO_ENCODED_RUSTFLAGS="$FLAGS"

cargo build --release -p sticker-app
BINARY="$CARGO_TARGET_DIR/release/stickgo"
[ -x "$BINARY" ] || die "cargo did not produce $BINARY"

VERSION="$(awk -F'"' '/^\[/{s=$0} s=="[workspace.package]" && /^version *=/{print $2; exit}' "$ROOT/Cargo.toml")"
[ -n "$VERSION" ] || die "no version in [workspace.package] of Cargo.toml"

step "Assembling $APP_NAME.app $VERSION"
# Assemble and sign outside dist, so a failure leaves the old bundle alone.
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/sticker-app.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
NEW="$STAGE/$APP_NAME.app"
MACOS="$NEW/Contents/MacOS"
RESOURCES="$NEW/Contents/Resources"
mkdir -p "$MACOS" "$RESOURCES/licenses"

cp "$BINARY" "$MACOS/stickgo"
cp "$FFMPEG_DIR/bin/ffmpeg" "$FFMPEG_DIR/bin/ffprobe" "$MACOS/"
chmod 755 "$MACOS/stickgo" "$MACOS/ffmpeg" "$MACOS/ffprobe"
cp "$ICON" "$RESOURCES/icon.icns"
cp -R "$FFMPEG_DIR/licenses/." "$RESOURCES/licenses/"
for name in LICENSE THIRD-PARTY-NOTICES.md; do
    if [ -f "$ROOT/$name" ]; then
        cp "$ROOT/$name" "$RESOURCES/licenses/"
    else
        echo "warning: $name is missing from the project root, the app goes without it" >&2
    fi
done

# Nothing from this machine's home folder may ship.
for name in stickgo ffmpeg ffprobe; do
    # grep -c reads to the end, so strings is never cut off under pipefail.
    found="$(strings -a "$MACOS/$name" | grep -cF -e "$HOME" -e "$ROOT" -e "$CARGO_DIR" || true)"
    [ "$found" = 0 ] || die "$name still contains $found strings with local paths"
done

cat > "$NEW/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>ru</string>
    <key>CFBundleDisplayName</key><string>$APP_NAME</string>
    <key>CFBundleExecutable</key><string>stickgo</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$APP_NAME</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
    <key>LSMinimumSystemVersion</key><string>$MACOS_TARGET</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>$COPYRIGHT</string>
</dict>
</plist>
PLIST
plutil -lint -s "$NEW/Contents/Info.plist"

step "Signing (ad hoc)"
xattr -cr "$NEW"
for name in ffmpeg ffprobe; do
    codesign --force --sign - --identifier "$BUNDLE_ID.$name" "$MACOS/$name"
done
codesign --force --sign - "$NEW"
codesign --verify --deep --strict "$NEW"

mkdir -p "$ROOT/dist"
rm -rf "$APP"
mv "$NEW" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"

step "Done"
echo "$APP"
du -sh "$APP"
warn_without_update_key
