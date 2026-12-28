#!/bin/bash
# Takes the raw window pictures for the GitHub page, from generated sample files.
#
#   scripts/readme/make_shots.sh
#
# Needs vendor/ffmpeg (scripts/build-ffmpeg.sh) and a full ffmpeg to make the
# samples (FFMPEG_GEN, default: ffmpeg from PATH). Writes scripts/readme/raw/*.png.
# A window opens for a moment for every picture.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
RAW="$ROOT/scripts/readme/raw"
GEN="${FFMPEG_GEN:-ffmpeg}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target/page}"
case "$TARGET" in /*) ;; *) TARGET="$ROOT/$TARGET" ;; esac

# The app runs with HOME set to this folder, so no path of this computer shows up.
WORK="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/stickgo-shots.XXXXXX")" && pwd -P)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$RAW"

# A throwaway copy of the app with one addition: SHOT_EMOJI=1 picks emoji mode,
# which otherwise takes a mouse click.
cp -R "$ROOT/Cargo.toml" "$ROOT/Cargo.lock" "$ROOT/crates" "$WORK/"
python3 -I - "$WORK/crates/app/src/demo.rs" <<'EOF'
import sys
path = sys.argv[1]
code = open(path, encoding="utf-8").read()
anchor = "        match self.demo.as_deref() {\n            None | Some(\"empty\") => {}"
assert anchor in code, "demo.rs has changed: update make_shots.sh"
extra = "        if std::env::var_os(\"SHOT_EMOJI\").is_some() {\n            model.set_mode(Mode::Emoji);\n        }\n"
open(path, "w", encoding="utf-8").write(code.replace(anchor, extra + anchor))
EOF
CARGO_TARGET_DIR="$TARGET" cargo build --offline --manifest-path "$WORK/Cargo.toml" -p sticker-app
APP="$TARGET/debug/stickgo"

make() { "$GEN" -v error -y "$@"; }
clip() { # file, source filter, seconds, extra encoder options
    local file=$1 source=$2 seconds=$3
    shift 3
    make -f lavfi -i "$source" -t "$seconds" -pix_fmt yuv420p "$@" "$file"
}

VIDEOS="$WORK/samples/videos"
EMOJI="$WORK/samples/emoji"
mkdir -p "$VIDEOS" "$EMOJI"
clip "$VIDEOS/01 котик прыгает.mp4" "testsrc2=s=1280x720:r=30" 2.4
make -f lavfi -i "mandelbrot=s=480x480:r=15" -t 2.8 "$VIDEOS/02 танец кактуса.gif"
clip "$VIDEOS/03 привет всем.mov" "smptehdbars=s=1080x1080:r=30" 6.3
clip "$VIDEOS/04 ракета.webm" "gradients=s=720x720:r=30:speed=0.03:seed=7" 2.0 -c:v libvpx-vp9 -b:v 1M
clip "$VIDEOS/05 кофе остывает.mp4" "rgbtestsrc=s=720x1280:r=25" 17.5
clip "$VIDEOS/06 машу лапой.mp4" "testsrc=s=640x480:r=30" 2.9
make -f lavfi -i "gradients=s=512x512:r=12:speed=0.02:seed=3" -t 2.0 "$EMOJI/01 сердечко.gif"
make -f lavfi -i "testsrc=s=600x600" -frames:v 1 "$EMOJI/02 звезда.png"
clip "$EMOJI/03 подмигивание.mp4" "testsrc2=s=720x720:r=30" 1.6
make -f lavfi -i "smptebars=s=1200x900" -frames:v 1 "$EMOJI/04 радуга.jpg"
clip "$EMOJI/05 огонёк.mp4" "gradients=s=1080x1350:r=30:speed=0.05:seed=5" 4.5

# name, folder of samples ("" for the empty window), further flags
shot() {
    local name=$1 samples=$2
    shift 2
    local home="$WORK/home-$name"
    mkdir -p "$home/Pictures"
    local args=(--theme=dark "--screenshot=$WORK/$name.bmp")
    if [ -n "$samples" ]; then
        cp -R "$samples" "$home/Pictures/мои стикеры"
        args+=("--add=$home/Pictures/мои стикеры")
    fi
    HOME="$home" STICKER_FFMPEG_DIR="$ROOT/vendor/ffmpeg/bin" "$APP" "${args[@]}" "$@"
    sips -s format png "$WORK/$name.bmp" --out "$RAW/$name.png" >/dev/null
    echo "raw/$name.png"
}

shot empty "" --demo=empty
shot ready "$VIDEOS"
shot "done" "$VIDEOS" --run
SHOT_EMOJI=1 shot emoji "$EMOJI"
