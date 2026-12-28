#!/bin/bash
# Smoke test of the embedded ffmpeg/ffprobe on inputs generated with lavfi.
#
#   scripts/smoke-test-ffmpeg.sh [bin-dir]    (default: vendor/ffmpeg/bin)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${1:-$ROOT/vendor/ffmpeg/bin}"
BIN="$(cd "$BIN" && pwd)"
ffmpeg() { "$BIN/ffmpeg" -hide_banner -nostdin -loglevel error -y "$@"; }
ffprobe() { "$BIN/ffprobe" -hide_banner -loglevel error "$@"; }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/sticker-smoke.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
cd "$WORK"

die() { echo "FAIL: $*" >&2; exit 1; }
pass() { echo "ok: $*"; }

# size_of <file>: codec,width,height,pix_fmt of the first video stream
size_of() {
    ffprobe -select_streams v:0 -show_entries stream=codec_name,width,height,pix_fmt \
        -of csv=p=0 "$1"
}
# alpha_range <file> [input options]: "min max" of the alpha plane over all frames
alpha_range() {
    local file=$1
    shift
    ffmpeg "$@" -i "$file" -vf "format=rgba,alphaextract,format=gray" \
        -f rawvideo -pix_fmt gray - \
        | od -An -v -tu1 \
        | awk 'BEGIN{lo=255;hi=0} {for(i=1;i<=NF;i++){v=$i+0; if(v<lo)lo=v; if(v>hi)hi=v}} END{print lo, hi}'
}

# Left half transparent, right half opaque.
ALPHA="format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(X,W/2),0,255)'"

# 1. RGBA PNG -> 512 px PNG
ffmpeg -f lavfi -i "testsrc2=size=800x600:duration=1:rate=1,$ALPHA" -frames:v 1 -update 1 in.png
ffmpeg -i in.png -vf scale=512:-1:flags=lanczos -frames:v 1 -update 1 out.png
got="$(size_of out.png)"
[ "$got" = "png,512,384,rgba" ] || die "PNG resize: got $got"
range="$(alpha_range out.png)"
[ "$range" = "0 255" ] || die "PNG alpha range: $range"
pass "RGBA PNG -> 512x384 PNG, alpha kept"

# 2. clip with alpha -> VP9 yuva420p WEBM and back
ffmpeg -f lavfi -i "testsrc2=size=512x512:duration=1:rate=30,$ALPHA" \
    -c:v libvpx-vp9 -pix_fmt yuva420p -b:v 400k -deadline good -cpu-used 4 -an alpha.webm
[ -s alpha.webm ] || die "empty WEBM"
tags="$(ffprobe -select_streams v:0 -show_entries stream_tags=alpha_mode -of csv=p=0 alpha.webm)"
[ "$tags" = 1 ] || die "WEBM has no alpha_mode=1 tag"
# -c:v before -i: ffmpeg's native VP9 decoder would drop the alpha plane.
ffmpeg -c:v libvpx-vp9 -i alpha.webm -frames:v 1 -update 1 back.png
got="$(size_of back.png)"
[ "$got" = "png,512,512,rgba" ] || die "WEBM decode: got $got"
range="$(alpha_range alpha.webm -c:v libvpx-vp9)"
read -r lo hi <<< "$range"
[ "$lo" -le 5 ] && [ "$hi" -ge 250 ] || die "alpha lost in WEBM round trip: $range"
pass "VP9 yuva420p WEBM round trip, alpha range $range"

# 3. ffprobe JSON
ffprobe -print_format json -show_format -show_streams alpha.webm > probe.json
/usr/bin/plutil -extract streams.0.codec_name raw -o - probe.json | grep -qx vp9 \
    || die "ffprobe JSON: codec_name"
/usr/bin/plutil -extract format.duration raw -o - probe.json | grep -q '^1\.0' \
    || die "ffprobe JSON: duration"
pass "ffprobe JSON output"

# 4. the muxers the app relies on, and the libvpx decoders
decoders="$("$BIN/ffmpeg" -hide_banner -decoders)"
for name in libvpx libvpx-vp9 h264 hevc av1 gif apng png mjpeg webp webp_anim bmp tiff; do
    echo "$decoders" | awk '{print $2}' | grep -qx -- "$name" || die "no decoder $name"
done
pass "expected decoders present"
ffmpeg -i alpha.webm -f null -
pass "null muxer"
