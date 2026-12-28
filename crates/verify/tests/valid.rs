//! Files that Telegram accepts must pass.

mod common;

use common::{passes, webp, Dir};
use sticker_core::OutputKind::{StaticEmoji, StaticSticker, VideoEmoji, VideoSticker};

#[test]
fn static_png() {
    let dir = Dir::new();
    for alpha in [false, true] {
        passes(&dir.png("s.png", "512x512", alpha, ""), StaticSticker);
        passes(&dir.png("e.png", "100x100", alpha, ""), StaticEmoji);
    }
    // The other side may be anything from 1 to 512.
    passes(&dir.png("thin.png", "512x1", false, ""), StaticSticker);
    passes(&dir.png("tall.png", "300x512", true, ""), StaticSticker);
}

#[test]
fn static_webp() {
    let dir = Dir::new();
    passes(&dir.file("s.webp", webp::STICKER), StaticSticker);
    passes(&dir.file("a.webp", webp::STICKER_ALPHA), StaticSticker);
    passes(&dir.file("e.webp", webp::EMOJI), StaticEmoji);
    passes(&dir.file("ea.webp", webp::EMOJI_ALPHA), StaticEmoji);
}

#[test]
fn video_sticker_exactly_three_seconds() {
    let dir = Dir::new();
    passes(&dir.webm("v.webm", "512x512", "30", 90), VideoSticker);
}

#[test]
fn video_sticker_with_alpha() {
    let dir = Dir::new();
    let path = dir.video("a.webm", "512x288", "30", 90, true, &[]);
    passes(&path, VideoSticker);
}

#[test]
fn video_emoji() {
    let dir = Dir::new();
    for alpha in [false, true] {
        let path = dir.video("e.webm", "100x100", "30", 90, alpha, &[]);
        passes(&path, VideoEmoji);
    }
}

/// Millisecond rounding of timestamps must not reject correct files.
#[test]
fn rounding_of_timestamps() {
    let dir = Dir::new();
    // Three seconds each; at 16 FPS the container says 3.001.
    for (rate, frames) in [("24", 72), ("16", 48), ("15", 45), ("30000/1001", 89)] {
        passes(&dir.webm("r.webm", "100x100", rate, frames), VideoEmoji);
    }
    // Two frames 33 ms apart, and a single frame.
    passes(&dir.webm("two.webm", "100x100", "30", 2), VideoEmoji);
    passes(&dir.webm("one.webm", "100x100", "30", 1), VideoEmoji);
}

/// The extension plays no part.
#[test]
fn name_does_not_matter() {
    let dir = Dir::new();
    let png = dir.png("s.png", "512x512", false, "");
    let named_webm = dir.0.join("картинка.webm");
    std::fs::rename(png, &named_webm).unwrap();
    passes(&named_webm, StaticSticker);

    let webm = dir.webm("v.webm", "100x100", "30", 5);
    // Windows allows no `"` in a name, and reads `a:b` as a stream of `a`.
    let names: &[&str] = if cfg!(windows) {
        &["ролик 1 %d 'x' %03d.png", "без расширения"]
    } else {
        &["ролик 1 \"%d\" 'x' %03d.png", "a:b.webm", "без расширения"]
    };
    for name in names {
        let renamed = dir.0.join(name);
        std::fs::copy(&webm, &renamed).unwrap();
        passes(&renamed, VideoEmoji);
    }
}

/// Uneven frame times, as in a GIF, are fine while no two frames are too close.
#[test]
fn variable_frame_rate() {
    let dir = Dir::new();
    // Gaps alternate between 40 and 200 ms, then a long hold.
    let timing = "setpts='(floor(N/2)*240+mod(N,2)*40+gte(N,10)*800)/(TB*1000)'";
    let extra = ["-vf", timing, "-fps_mode", "passthrough"];
    for alpha in [false, true] {
        let path = dir.video("vfr.webm", "100x100", "100", 12, alpha, &extra);
        passes(&path, VideoEmoji);
    }
}
