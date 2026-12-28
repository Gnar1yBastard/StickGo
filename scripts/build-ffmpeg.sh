#!/bin/bash
# Builds the arm64 ffmpeg and ffprobe that are embedded into StickGo.app:
# LGPL, no network, libvpx linked statically, only system dynamic libraries.
#
#   scripts/build-ffmpeg.sh
#
# Optional environment:
#   SOURCE_CACHE=dir   keep and reuse the downloaded archives (checksums are
#                      still verified on every run)
#   KEEP_BUILD=1       do not delete the temporary build directory
set -euo pipefail

FFMPEG_VERSION=9.1
FFMPEG_SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
FFMPEG_URL="https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz"
# "FFmpeg release signing key", as published on https://ffmpeg.org/download.html
FFMPEG_KEY=FCF986EA15E6E293A5644F10B4322F04D67658D8

# Tag v1.17.0 is commit 6df3ec34557879fff673706f4a1d9fbd0f3a6f0e, both on
# chromium.googlesource.com/webm/libvpx and in the official GitHub mirror.
LIBVPX_VERSION=1.17.0
LIBVPX_SHA256=1020f184046187baa2985dbde38e0691f49c44088bca7a1842b0236c6081dc0a
LIBVPX_URL="https://github.com/webmproject/libvpx/archive/refs/tags/v${LIBVPX_VERSION}.tar.gz"

MACOS_TARGET=12.0

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/vendor/ffmpeg"

die() { echo "error: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }

[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] \
    || die "this script builds on Apple Silicon macOS only"

# gpg usually comes from Homebrew, so look it up before PATH is narrowed.
GPG="$(command -v gpg || true)"
[ -z "${SOURCE_CACHE:-}" ] || { mkdir -p "$SOURCE_CACHE"; SOURCE_CACHE="$(cd "$SOURCE_CACHE" && pwd)"; }

# Only the system toolchain: nothing from Homebrew may leak into the binaries.
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export MACOSX_DEPLOYMENT_TARGET="$MACOS_TARGET"
unset CPATH C_INCLUDE_PATH LIBRARY_PATH PKG_CONFIG_PATH CFLAGS CPPFLAGS LDFLAGS
export LC_ALL=C

xcrun --find clang >/dev/null 2>&1 || die "install the command line tools: xcode-select --install"
JOBS="$(sysctl -n hw.ncpu)"

# ffmpeg's configure breaks on spaces, and the project path may contain them.
WORK="$(mktemp -d "${TMPDIR:-/tmp}/sticker-ffmpeg.XXXXXX")"
case "$WORK" in
    *" "*) rmdir "$WORK"; WORK="$(mktemp -d /tmp/sticker-ffmpeg.XXXXXX)" ;;
esac
cleanup() {
    status=$?
    if [ "$status" -ne 0 ]; then
        echo "build failed; the directory is kept for inspection: $WORK" >&2
    elif [ -n "${KEEP_BUILD:-}" ]; then
        echo "build directory kept: $WORK"
    else
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

# fetch <url> <sha256> <file>
fetch() {
    local url=$1 sha=$2 file=$3
    local cached="${SOURCE_CACHE:-}"
    if [ -n "$cached" ] && [ -f "$cached/$file" ]; then
        cp "$cached/$file" "$WORK/$file"
    else
        curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fSL --retry 3 \
            -o "$WORK/$file" "$url"
    fi
    echo "$sha  $WORK/$file" | shasum -a 256 -c - >/dev/null \
        || die "SHA-256 mismatch for $file (expected $sha)"
    echo "$file: SHA-256 ok"
    if [ -n "$cached" ] && [ ! -f "$cached/$file" ]; then
        cp "$WORK/$file" "$cached/$file"
    fi
}

step "Downloading sources"
FFMPEG_TAR="ffmpeg-${FFMPEG_VERSION}.tar.xz"
LIBVPX_TAR="libvpx-${LIBVPX_VERSION}.tar.gz"
fetch "$FFMPEG_URL" "$FFMPEG_SHA256" "$FFMPEG_TAR"
fetch "$LIBVPX_URL" "$LIBVPX_SHA256" "$LIBVPX_TAR"

# The signature is an extra check on top of the pinned hash. The key is never
# imported automatically.
if [ -z "$GPG" ]; then
    echo "gpg not found: ffmpeg's signature is NOT checked (the pinned SHA-256 was)"
elif ! "$GPG" --list-keys "$FFMPEG_KEY" >/dev/null 2>&1; then
    echo "ffmpeg release key is not in your keyring: signature NOT checked."
    echo "  to enable: curl https://ffmpeg.org/ffmpeg-devel.asc | gpg --import"
else
    curl --proto '=https' --tlsv1.2 -fSL --retry 3 -o "$WORK/$FFMPEG_TAR.asc" "$FFMPEG_URL.asc"
    "$GPG" --status-fd 1 --verify "$WORK/$FFMPEG_TAR.asc" "$WORK/$FFMPEG_TAR" \
        | grep -q "VALIDSIG $FFMPEG_KEY" || die "bad signature on $FFMPEG_TAR"
    echo "$FFMPEG_TAR: signature ok"
fi

mkdir "$WORK/ffmpeg" "$WORK/libvpx" "$WORK/vpx-build" "$WORK/deps"
tar -xf "$WORK/$FFMPEG_TAR" -C "$WORK/ffmpeg" --strip-components 1
tar -xf "$WORK/$LIBVPX_TAR" -C "$WORK/libvpx" --strip-components 1

step "Building libvpx $LIBVPX_VERSION"
(
    cd "$WORK/vpx-build"
    # High bit depth: without it the libvpx decoder rejects 10-bit VP9 inputs.
    ../libvpx/configure \
        --target=arm64-darwin21-gcc \
        --prefix="$WORK/deps" \
        --enable-static --disable-shared --enable-pic \
        --enable-vp8 --disable-vp8-encoder \
        --enable-vp9 --enable-vp9-highbitdepth \
        --disable-examples --disable-tools --disable-docs --disable-unit-tests \
        --disable-webm-io --disable-libyuv \
        --extra-cflags="-mmacosx-version-min=$MACOS_TARGET"
    make -j"$JOBS"
    make install
) > "$WORK/libvpx.log" 2>&1 || { tail -40 "$WORK/libvpx.log" >&2; die "libvpx build failed"; }

step "Building ffmpeg $FFMPEG_VERSION"
(
    cd "$WORK/ffmpeg"
    # --disable-autodetect keeps other libraries out, so the wanted system ones
    # (and threads) are named explicitly. All native decoders, demuxers, parsers
    # and filters stay enabled; inputs vary.
    # Relative -I/-L keep the temporary path out of the recorded configuration.
    ./configure \
        --cc=clang --arch=arm64 \
        --enable-static --disable-shared \
        --disable-autodetect \
        --enable-pthreads --enable-zlib --enable-bzlib --enable-videotoolbox \
        --disable-network --disable-doc --disable-ffplay --disable-debug \
        --enable-libvpx \
        --disable-encoders \
        --enable-encoder=libvpx_vp9,png,rawvideo,wrapped_avframe,pcm_s16le \
        --disable-muxers \
        --enable-muxer=webm,image2,null,rawvideo \
        --disable-indevs --enable-indev=lavfi --disable-outdevs \
        --pkg-config=false \
        --extra-cflags="-mmacosx-version-min=$MACOS_TARGET -I../deps/include" \
        --extra-ldflags="-mmacosx-version-min=$MACOS_TARGET -L../deps/lib"
    make -j"$JOBS" ffmpeg ffprobe
) > "$WORK/ffmpeg.log" 2>&1 || {
    tail -40 "$WORK/ffmpeg.log" >&2
    tail -40 "$WORK/ffmpeg/ffbuild/config.log" >&2 2>/dev/null || true
    die "ffmpeg build failed"
}

step "Checking the binaries"
for name in ffmpeg ffprobe; do
    bin="$WORK/ffmpeg/$name"
    codesign --force --sign - "$bin"
    [ "$(lipo -archs "$bin")" = arm64 ] || die "$name is not arm64"
    minos="$(otool -l "$bin" | awk '/LC_BUILD_VERSION/{f=1} f && $1=="minos"{print $2; exit}')"
    [ "$minos" = "$MACOS_TARGET" ] || die "$name targets macOS '$minos', expected $MACOS_TARGET"
    foreign="$(otool -L "$bin" | tail -n +2 | awk '{print $1}' \
        | grep -v -e '^/usr/lib/' -e '^/System/Library/' || true)"
    [ -z "$foreign" ] || die "$name links non-system libraries: $foreign"
done
license="$("$WORK/ffmpeg/ffmpeg" -hide_banner -L)"
case "$license" in
    *"Lesser General Public"*) ;;
    *) die "ffmpeg is not an LGPL build" ;;
esac

step "Installing into vendor/ffmpeg"
mkdir -p "$DEST/bin" "$DEST/licenses/ffmpeg" "$DEST/licenses/libvpx"
for name in ffmpeg ffprobe; do
    cp "$WORK/ffmpeg/$name" "$DEST/bin/.$name.new"
    mv -f "$DEST/bin/.$name.new" "$DEST/bin/$name"
done
cp "$WORK/ffmpeg/LICENSE.md" "$WORK/ffmpeg/COPYING.LGPLv2.1" "$DEST/licenses/ffmpeg/"
cp "$WORK/libvpx/LICENSE" "$WORK/libvpx/PATENTS" "$WORK/libvpx/AUTHORS" "$DEST/licenses/libvpx/"
{
    echo "ffmpeg and ffprobe are separate programs, built by scripts/build-ffmpeg.sh"
    echo "from unmodified sources, under the LGPL 2.1 or later."
    echo
    echo "FFmpeg $FFMPEG_VERSION: $FFMPEG_URL"
    echo "  SHA-256 $FFMPEG_SHA256"
    echo "libvpx $LIBVPX_VERSION: $LIBVPX_URL"
    echo "  SHA-256 $LIBVPX_SHA256"
    echo
    "$DEST/bin/ffmpeg" -hide_banner -buildconf
} > "$DEST/licenses/SOURCES.txt"

step "Smoke test"
"$ROOT/scripts/smoke-test-ffmpeg.sh" "$DEST/bin"

step "Done"
ls -l "$DEST/bin"
