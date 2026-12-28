//! End to end: real media through `scan` and `start`. Every `Done` output has
//! already passed `sticker_verify`; the checks here look at it independently.

mod common;

use common::*;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use sticker_core::{limits, EmojiFit, Event, FileStatus, MediaKind, Mode};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// Red with a fully transparent left half.
fn half_clear(size: &str) -> String {
    format!(
        "color=red:s={size},format=rgba,\
         geq=r=255:g=0:b=0:a='255*gte(X,W/2)'"
    )
}

/// Three vertical stripes: red, green, blue.
const STRIPES: &str = "color=red:s=300x100,drawbox=x=100:w=100:h=100:color=#00ff00:t=fill,\
                       drawbox=x=200:w=100:h=100:color=blue:t=fill";

// ------------------------------------------------------------------- video

#[test]
fn long_video_is_sped_up_not_trimmed() {
    let dir = Dir::new();
    let input = dir.path("long.mp4");
    // Red, and blue only during the last half second.
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=640x360:r=60:d=7,\
             drawbox=w=iw:h=ih:color=blue:t=fill:enable='gte(t,6.5)'",
            "-f",
            "lavfi",
            "-i",
            "sine=d=7",
            "-pix_fmt",
            "yuv420p",
            "-shortest",
        ],
        &input,
    );
    let found = source(&input);
    assert_eq!((found.width, found.height), (640, 360));
    assert_eq!(found.media, MediaKind::Animated);
    assert!((found.duration_secs.unwrap() - 7.0).abs() < 0.05);

    let (output, bytes, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (512, 288));
    assert_eq!((p.codec.as_str(), p.pix_fmt.as_str()), ("vp9", "yuv420p"));
    assert_eq!(p.streams, 1, "audio must be gone");
    assert!(p.duration <= 3.0 && p.duration > 2.9, "{p:?}");
    assert!((p.fps - 30.0).abs() < 0.1, "{p:?}");
    assert!(bytes <= limits::MAX_VIDEO_BYTES);
    assert!((speed - 7.0 / (89.0 / 30.0)).abs() < 0.02, "{speed}");

    let frames = pixels(&output);
    assert_colour(frames.at(0, 256, 144), RED);
    assert_colour(frames.at(frames.count() - 1, 256, 144), BLUE);
}

#[test]
fn noisy_video_is_squeezed_under_the_limit() {
    let dir = Dir::new();
    let input = dir.path("noise.mp4");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=gray:s=512x512:r=30:d=2,noise=alls=90:allf=t+u",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "18",
        ],
        &input,
    );
    let (output, bytes, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!(
        (p.width, p.height),
        (512, 512),
        "dimensions are never lowered"
    );
    assert!(bytes <= limits::MAX_VIDEO_BYTES, "{bytes}");
    // The bit rate was aimed at the limit, not just pushed to the floor.
    assert!(bytes > limits::MAX_VIDEO_BYTES / 3, "{bytes}");
    assert!(p.duration <= 3.0);
    assert_eq!(speed, 1.0);
}

#[test]
fn noisy_video_emoji_is_squeezed_under_its_own_limit() {
    let dir = Dir::new();
    let input = dir.path("noise.mp4");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=gray:s=100x100:r=30:d=2.9,noise=alls=100:allf=t+u",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "10",
        ],
        &input,
    );
    let (output, bytes, _) = one(&input, Mode::Emoji, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (100, 100));
    assert!(bytes <= limits::MAX_VIDEO_EMOJI_BYTES, "{bytes}");
    // It did have to be squeezed, and not to the floor.
    assert!(bytes > limits::MAX_VIDEO_EMOJI_BYTES / 2, "{bytes}");
}

#[test]
fn short_vertical_clip_keeps_its_speed_and_rate() {
    let dir = Dir::new();
    let input = dir.path("short.mp4");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=240x320:r=10:d=1.5",
            "-pix_fmt",
            "yuv420p",
        ],
        &input,
    );
    let (output, _, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (384, 512));
    assert_eq!(speed, 1.0);
    assert_eq!(p.frames, 15);
    assert!((p.duration - 1.5).abs() < 0.01, "{p:?}");
    assert!((p.fps - 10.0).abs() < 0.1, "{p:?}");
}

#[test]
fn rotation_metadata_turns_the_dimensions() {
    let dir = Dir::new();
    let flat = dir.path("flat.mp4");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=320x160:r=10:d=1",
            "-pix_fmt",
            "yuv420p",
        ],
        &flat,
    );
    let turned = dir.path("turned.mp4");
    make(
        &[
            "-display_rotation",
            "90",
            "-i",
            flat.to_str().unwrap(),
            "-c",
            "copy",
        ],
        &turned,
    );
    let found = source(&turned);
    assert_eq!((found.width, found.height), (160, 320));
    let (output, ..) = one(&turned, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (256, 512));
}

#[test]
fn stills_are_told_from_animations() {
    let dir = Dir::new();
    let apng = dir.path("moving.png");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=64x48:r=10:d=2",
            "-f",
            "apng",
        ],
        &apng,
    );
    let found = source(&apng);
    assert_eq!(found.media, MediaKind::Animated);
    assert!((found.duration_secs.unwrap() - 2.0).abs() < 0.01);
    let (output, ..) = one(&apng, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    assert_eq!(probe(&output).frames, 20);

    let gif = dir.path("single.gif");
    make(
        &["-f", "lavfi", "-i", "testsrc=s=64x48", "-frames:v", "1"],
        &gif,
    );
    let webp = dir.path("single.webp");
    std::fs::write(&webp, include_bytes!("fixtures/still.webp")).unwrap();
    for path in [gif, webp] {
        let found = source(&path);
        assert_eq!(found.media, MediaKind::Image, "{path:?}");
        assert_eq!(found.duration_secs, None);
    }
}

#[test]
fn anamorphic_pixels_become_square() {
    let dir = Dir::new();
    let input = dir.path("wide.mkv");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=300x200:r=10:d=1",
            "-pix_fmt",
            "yuv420p",
            "-aspect",
            "16:9",
        ],
        &input,
    );
    let found = source(&input);
    assert_eq!((found.width, found.height), (356, 200));
    let (output, ..) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (512, 288));
}

#[test]
fn transparent_gif_stays_transparent() {
    let dir = Dir::new();
    let input = dir.path("clear.gif");
    let graph = format!(
        "{},split[a][b];[a]palettegen=reserve_transparent=1[p];[b][p]paletteuse",
        half_clear("64x64:r=10:d=1")
    );
    make(&["-f", "lavfi", "-i", &graph], &input);

    let (video, ..) = one(
        &input,
        Mode::VideoSticker,
        EmojiFit::Pad,
        &dir.path("video"),
    );
    let p = probe(&video);
    assert!(p.alpha_mode, "{p:?}");
    assert_eq!((p.width, p.height, p.frames), (512, 512, 10));
    let frames = pixels(&video);
    assert_colour(frames.at(0, 100, 256), CLEAR);
    assert_colour(frames.at(9, 400, 256), RED);

    // The first frame of an animation makes a static sticker.
    let (still, ..) = one(
        &input,
        Mode::StaticSticker,
        EmojiFit::Pad,
        &dir.path("still"),
    );
    let frames = pixels(&still);
    assert_colour(frames.at(0, 100, 256), CLEAR);
    assert_colour(frames.at(0, 400, 256), RED);
}

#[test]
fn transparent_webm_stays_transparent() {
    let dir = Dir::new();
    let input = dir.path("clear.webm");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            &half_clear("128x64:r=30:d=4"),
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
        ],
        &input,
    );
    let (output, _, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    assert!(speed > 1.3);
    let p = probe(&output);
    assert!(p.alpha_mode && p.duration <= 3.0, "{p:?}");
    let frames = pixels(&output);
    let last = frames.count() - 1;
    assert_colour(frames.at(last, 100, 128), CLEAR);
    assert_colour(frames.at(last, 400, 128), RED);
}

#[test]
fn animated_webp_is_recognised_and_keeps_its_timing() {
    let dir = Dir::new();
    let input = dir.path("moving.webp");
    // Two half transparent frames, red for 0.4 s and blue for 0.6 s (img2webp).
    std::fs::write(&input, include_bytes!("fixtures/anim.webp")).unwrap();
    let found = source(&input);
    assert_eq!(found.media, MediaKind::Animated);
    assert_eq!((found.width, found.height), (60, 40));
    assert!((found.duration_secs.unwrap() - 1.0).abs() < 0.01);

    let (output, _, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    assert_eq!(speed, 1.0);
    let p = probe(&output);
    assert!((p.duration - 1.0).abs() < 0.04, "{p:?}");
    let frames = pixels(&output);
    assert_colour(frames.at(0, 400, 170), RED);
    assert_colour(frames.at(0, 100, 170), CLEAR);
    assert_colour(frames.at(frames.count() - 1, 400, 170), BLUE);
}

#[test]
fn slow_long_animation_stays_within_three_seconds() {
    let dir = Dir::new();
    // Five frames of two seconds each.
    let input = dir.path("slow.gif");
    make(&["-f", "lavfi", "-i", "testsrc=s=64x64:r=1/2:d=10"], &input);
    let (output, _, speed) = one(&input, Mode::VideoSticker, EmojiFit::Pad, &dir.path("out"));
    assert!(speed > 3.0);
    let p = probe(&output);
    assert_eq!(p.frames, 5, "{p:?}");
    assert!(p.duration <= 3.0 && p.duration > 2.9, "{p:?}");
}

#[test]
fn webm_without_duration_is_measured() {
    let dir = Dir::new();
    let input = dir.path("stream.webm");
    // Written to a pipe, so the muxer cannot go back and store the duration.
    let mut child = Command::new(generator())
        .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=64x64:r=20:d=4"])
        .args(["-c:v", "libvpx-vp9", "-f", "webm", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut file = std::fs::File::create(&input).unwrap();
    std::io::copy(&mut child.stdout.take().unwrap(), &mut file).unwrap();
    assert!(child.wait().unwrap().success());
    let found = source(&input);
    assert!(
        (found.duration_secs.unwrap() - 4.0).abs() < 0.06,
        "{found:?}"
    );
}

// ------------------------------------------------------------------ static

#[test]
fn static_stickers_scale_the_longer_side_to_512() {
    let dir = Dir::new();
    for (name, source_size, expected) in [
        ("wide.png", "1000x500", (512, 256)),
        ("tall.jpg", "300x900", (171, 512)),
        ("tiny.png", "8x4", (512, 256)),
        ("line.png", "2000x2", (512, 1)),
    ] {
        let input = dir.path(name);
        picture(&format!("color=red:s={source_size},format=rgb24"), &input);
        let (output, bytes, speed) =
            one(&input, Mode::StaticSticker, EmojiFit::Pad, &dir.path("out"));
        let p = probe(&output);
        assert_eq!((p.width, p.height), expected, "{name}");
        assert_eq!((p.codec.as_str(), p.frames), ("png", 1));
        assert!(bytes <= limits::MAX_STATIC_BYTES);
        assert_eq!(speed, 1.0);
    }
}

#[test]
fn large_noisy_picture_loses_colours_not_pixels() {
    let dir = Dir::new();
    let input = dir.path("noise.png");
    picture(
        "color=gray:s=512x512,format=rgba,noise=alls=100:allf=u,\
         geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='255*gte(X,32)'",
        &input,
    );
    assert!(std::fs::metadata(&input).unwrap().len() > limits::MAX_STATIC_BYTES);
    let (output, bytes, _) = one(&input, Mode::StaticSticker, EmojiFit::Pad, &dir.path("out"));
    assert!(bytes <= limits::MAX_STATIC_BYTES);
    let p = probe(&output);
    assert_eq!((p.width, p.height), (512, 512));
    let frame = pixels(&output);
    assert_eq!(frame.at(0, 10, 10)[3], 0);
    assert_eq!(frame.at(0, 200, 200)[3], 255);
}

#[test]
fn exif_rotation_is_applied_and_exif_removed() {
    let dir = Dir::new();
    let input = dir.path("photo.jpg");
    picture("color=red:s=640x320", &input);
    // Insert an EXIF block saying "turn 90° clockwise".
    let jpeg = std::fs::read(&input).unwrap();
    let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
    exif.extend_from_slice(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
    let mut turned = jpeg[..2].to_vec();
    turned.extend_from_slice(&[0xff, 0xe1]);
    turned.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
    turned.extend_from_slice(&exif);
    turned.extend_from_slice(&jpeg[2..]);
    std::fs::write(&input, turned).unwrap();

    let found = source(&input);
    assert_eq!((found.width, found.height), (320, 640));
    let (output, ..) = one(&input, Mode::StaticSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (256, 512));
    let png = std::fs::read(&output).unwrap();
    assert!(!png.windows(4).any(|w| w == b"eXIf"));
}

/// A 1600x1200 photo, red on the left and blue on the right, stored as tiles.
/// The file was made with `sips`, which only macOS has.
#[test]
fn heic_photo_is_read_whole() {
    let dir = Dir::new();
    let input = dir.path("photo.heic");
    std::fs::write(&input, include_bytes!("fixtures/photo.heic")).unwrap();

    let found = source(&input);
    assert_eq!(found.media, MediaKind::Image);
    assert_eq!((found.width, found.height), (1600, 1200));
    let (output, ..) = one(&input, Mode::StaticSticker, EmojiFit::Pad, &dir.path("out"));
    let p = probe(&output);
    assert_eq!((p.width, p.height), (512, 384));
    let frame = pixels(&output);
    assert_colour(frame.at(0, 100, 192), RED);
    assert_colour(frame.at(0, 400, 192), BLUE);
}

// ------------------------------------------------------------------- emoji

#[test]
fn static_emoji_pad_and_crop() {
    let dir = Dir::new();
    let wide = dir.path("wide.png");
    picture(STRIPES, &wide);
    let tall = dir.path("tall.png");
    picture("color=blue:s=50x200", &tall);
    let square = dir.path("square.png");
    picture("color=red:s=37x37,format=rgb24", &square);
    let clear = dir.path("clear.png");
    picture(&half_clear("200x100"), &clear);

    let pad = |input: &Path, out: &str| {
        let (output, ..) = one(input, Mode::Emoji, EmojiFit::Pad, &dir.path(out));
        assert_eq!(output.extension().unwrap(), "png");
        let p = probe(&output);
        assert_eq!((p.width, p.height), (100, 100));
        (p, pixels(&output))
    };
    let crop = |input: &Path, out: &str| {
        let (output, ..) = one(input, Mode::Emoji, EmojiFit::Crop, &dir.path(out));
        let p = probe(&output);
        assert_eq!((p.width, p.height), (100, 100));
        (p, pixels(&output))
    };

    let (_, frame) = pad(&wide, "a");
    assert_colour(frame.at(0, 50, 5), CLEAR);
    assert_colour(frame.at(0, 50, 95), CLEAR);
    assert_colour(frame.at(0, 15, 50), RED);
    assert_colour(frame.at(0, 50, 50), GREEN);
    assert_colour(frame.at(0, 85, 50), BLUE);

    let (_, frame) = pad(&tall, "b");
    assert_colour(frame.at(0, 5, 50), CLEAR);
    assert_colour(frame.at(0, 50, 50), BLUE);

    // Nothing to pad: no alpha channel is added.
    let (p, frame) = pad(&square, "c");
    assert_eq!(p.pix_fmt, "rgb24");
    assert_colour(frame.at(0, 1, 1), RED);

    // Only the middle stripe survives the crop.
    let (p, frame) = crop(&wide, "d");
    assert_eq!(p.pix_fmt, "rgb24");
    for x in [3, 50, 96] {
        assert_colour(frame.at(0, x, 50), GREEN);
    }

    let (_, frame) = crop(&tall, "e");
    assert_colour(frame.at(0, 2, 2), BLUE);

    let (_, frame) = crop(&clear, "f");
    assert_colour(frame.at(0, 10, 50), CLEAR);
    assert_colour(frame.at(0, 90, 50), RED);
}

#[test]
fn video_emoji_pad_and_crop() {
    let dir = Dir::new();
    let wide = dir.path("wide.mp4");
    let square = dir.path("square.mp4");
    for (graph, path) in [
        (format!("{STRIPES}[v];[v]loop=loop=9:size=1"), &wide),
        ("color=red:s=64x64:r=10:d=1".to_string(), &square),
    ] {
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                &graph,
                "-pix_fmt",
                "yuv420p",
                "-frames:v",
                "10",
            ],
            path,
        );
    }
    let emoji = |input: &Path, fit, out: &str| {
        let (output, bytes, _) = one(input, Mode::Emoji, fit, &dir.path(out));
        assert_eq!(output.extension().unwrap(), "webm");
        assert!(bytes <= limits::MAX_VIDEO_EMOJI_BYTES);
        let p = probe(&output);
        assert_eq!((p.width, p.height, p.streams), (100, 100, 1));
        assert!(p.duration <= 3.0);
        (p, pixels(&output))
    };

    let (p, frame) = emoji(&wide, EmojiFit::Pad, "pad");
    assert!(p.alpha_mode);
    assert_colour(frame.at(0, 50, 5), CLEAR);
    assert_colour(frame.at(0, 50, 50), GREEN);

    let (p, frame) = emoji(&wide, EmojiFit::Crop, "crop");
    assert!(!p.alpha_mode);
    for x in [4, 50, 95] {
        assert_colour(frame.at(0, x, 50), GREEN);
    }

    let (p, frame) = emoji(&square, EmojiFit::Pad, "square");
    assert!(!p.alpha_mode);
    assert_colour(frame.at(0, 2, 2), RED);
}

// ------------------------------------------------------------ names, files

#[test]
fn colliding_names_overwrite_nothing() {
    let dir = Dir::new();
    for (path, colour) in [
        ("a/pic.png", "red"),
        ("b/pic.png", "blue"),
        ("c/PIC.png", "#00ff00"),
    ] {
        picture(&format!("color={colour}:s=16x16"), &dir.path(path));
    }
    let out = dir.path("out");
    std::fs::create_dir(&out).unwrap();
    std::fs::write(out.join("pic.png"), b"precious").unwrap();

    let scanned = sticker_engine::scan(&tools(), &[dir.path("a"), dir.path("b"), dir.path("c")]);
    let before = std::fs::read(dir.path("a/pic.png")).unwrap();
    let outcome = convert(&scanned.files, Mode::StaticSticker, EmojiFit::Pad, &out);
    let name = |i| {
        outcome
            .done(i)
            .0
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        (name(0), name(1), name(2)),
        (
            "pic (2).png".into(),
            "pic (3).png".into(),
            "PIC (4).png".into()
        )
    );
    assert_eq!(std::fs::read(out.join("pic.png")).unwrap(), b"precious");
    assert_eq!(std::fs::read(dir.path("a/pic.png")).unwrap(), before);
    assert_colour(pixels(outcome.done(1).0).at(0, 5, 5), BLUE);
    // No temporary files, and no marker in a folder that had something in it.
    assert_eq!(
        dir.names("out"),
        ["PIC (4).png", "pic (2).png", "pic (3).png", "pic.png"]
    );
}

#[test]
fn awkward_names_reach_the_right_file() {
    let dir = Dir::new();
    let folder = dir.path("Мои 100% стикеры");
    // `a%d.png` must not be read as the sequence that starts with `a1.png`.
    picture("color=blue:s=16x16", &folder.join("a1.png"));
    let quotes_and_colon = if cfg!(windows) {
        // Windows allows neither `"` nor `:` in a name.
        ["кот с пробелом 'и' [скобками].png", "x;y, %03d & ^.jpg"]
    } else {
        ["кот с пробелом 'и' \"кавычками\".png", "x:y %03d.jpg"]
    };
    let names = [
        "a%d.png",
        "-dash.png",
        quotes_and_colon[0],
        quotes_and_colon[1],
        ".hidden-explicit.png",
    ];
    for name in names {
        picture("color=red:s=16x16", &folder.join(name));
    }
    let inputs: Vec<_> = names.iter().map(|n| folder.join(n)).collect();
    let scanned = sticker_engine::scan(&tools(), &inputs);
    assert_eq!(scanned.rejected, vec![]);
    assert_eq!(scanned.files.len(), names.len());

    let out = dir.path("вывод %d");
    let outcome = convert(&scanned.files, Mode::StaticSticker, EmojiFit::Pad, &out);
    for (index, file) in scanned.files.iter().enumerate() {
        let (output, ..) = outcome.done(index);
        let stem = file.path.file_stem().unwrap().to_str().unwrap();
        assert_eq!(
            output.file_name().unwrap().to_str().unwrap(),
            format!("{}.png", stem.trim_start_matches('.'))
        );
        assert_colour(pixels(output).at(0, 256, 256), RED);
    }

    // The same for a video output.
    let clip = folder.join("-клип %d.gif");
    make(&["-f", "lavfi", "-i", "color=red:s=16x16:r=5:d=1"], &clip);
    let (output, ..) = one(&clip, Mode::VideoSticker, EmojiFit::Pad, &out);
    assert_eq!(output.file_name().unwrap(), "-клип %d.webm");
}

/// A link to a folder. Windows gets a junction: a symlink needs rights there.
fn folder_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(made.status.success(), "mklink failed for {link:?}");
    }
}

/// The attribute does on Windows what a leading dot does elsewhere.
#[cfg(windows)]
#[test]
fn hidden_attribute_is_skipped() {
    let dir = Dir::new();
    let root = dir.path("root");
    picture("color=red:s=16x16", &root.join("seen.png"));
    picture("color=red:s=16x16", &root.join("hidden.png"));
    picture("color=red:s=16x16", &root.join("secret").join("inside.png"));
    for name in ["hidden.png", "secret"] {
        let status = Command::new("attrib").arg("+h").arg(root.join(name)).status();
        assert!(status.unwrap().success());
    }
    let scanned = sticker_engine::scan(&tools(), &[root]);
    assert_eq!(scanned.files.len(), 1, "{:?}", scanned.files);
}

/// Deeper than the old Windows limit of 260 characters, with Cyrillic, spaces
/// and `%`, for all kinds of output.
#[test]
fn long_and_awkward_paths() {
    let dir = Dir::new();
    let mut folder = dir.path("Очень длинный путь 100%");
    for _ in 0..6 {
        folder.push("ещё одна папка с пробелами и %20 в имени");
    }
    let still = folder.join("картинка 50%.png");
    picture("color=red:s=16x16", &still);
    let clip = folder.join("ролик 50%.gif");
    make(&["-f", "lavfi", "-i", "color=red:s=16x16:r=5:d=1"], &clip);
    assert!(clip.as_os_str().len() > 300);
    let out = folder.join("результат %d");
    one(&still, Mode::StaticSticker, EmojiFit::Pad, &out);
    one(&clip, Mode::VideoSticker, EmojiFit::Pad, &out);
}

#[test]
fn scan_walks_folders_and_rejects_broken_files() {
    let dir = Dir::new();
    let root = dir.path("root");
    for name in ["img10.png", "img2.png", "sub/img1.png", "Альбом/фото.png"] {
        picture("color=red:s=16x16", &root.join(name));
    }
    picture("color=red:s=16x16", &root.join(".hidden.png"));
    picture("color=red:s=16x16", &root.join(".cache/inside.png"));
    std::fs::write(root.join("notes.txt"), "not media").unwrap();
    std::fs::write(root.join("code.ts"), "export const a = 1;\n".repeat(20)).unwrap();
    std::fs::write(root.join("broken.png"), b"\x89PNG\r\n\x1a\nnonsense").unwrap();
    std::fs::write(root.join("broken.mp4"), b"nonsense").unwrap();
    std::fs::write(root.join("broken.heic"), b"nonsense").unwrap();
    std::fs::write(root.join("empty.jpg"), b"").unwrap();
    // Loops must end.
    folder_link(&root, &root.join("sub").join("back"));
    folder_link(&root.join("sub"), &root.join("sub").join("self"));

    // A folder of results, made by the engine itself, is skipped.
    let results = root.join("results");
    one(
        &root.join("img2.png"),
        Mode::StaticSticker,
        EmojiFit::Pad,
        &results,
    );

    let missing = dir.path("missing.png");
    let scanned = sticker_engine::scan(&tools(), &[root.clone(), missing, root.join("img2.png")]);
    let relative = |p: &Path| {
        p.strip_prefix(&root)
            .map(|p| p.to_str().unwrap().replace('\\', "/"))
    };
    let files: Vec<_> = scanned
        .files
        .iter()
        .map(|f| relative(&f.path).unwrap())
        .collect();
    assert_eq!(
        files,
        ["img2.png", "img10.png", "sub/img1.png", "Альбом/фото.png"],
        "{files:?}"
    );
    let mut rejected: Vec<_> = scanned
        .rejected
        .iter()
        .map(|(p, why)| {
            assert!(why.chars().any(|c| ('а'..='я').contains(&c)), "{why}");
            p.file_name().unwrap().to_str().unwrap()
        })
        .collect();
    rejected.sort_unstable();
    assert_eq!(
        rejected,
        [
            "broken.heic",
            "broken.mp4",
            "broken.png",
            "empty.jpg",
            "missing.png"
        ]
    );

    // A still picture does not fit the video mode.
    let outcome = convert(
        &scanned.files[..1],
        Mode::VideoSticker,
        EmojiFit::Pad,
        &dir.path("none"),
    );
    assert!(matches!(outcome.statuses[0], FileStatus::Skipped(_)));
}

#[test]
fn a_file_that_vanished_fails_alone() {
    let dir = Dir::new();
    picture("color=red:s=16x16", &dir.path("gone.png"));
    picture("color=red:s=16x16", &dir.path("here.png"));
    let files = [source(&dir.path("gone.png")), source(&dir.path("here.png"))];
    std::fs::remove_file(dir.path("gone.png")).unwrap();
    let outcome = convert(&files, Mode::StaticSticker, EmojiFit::Pad, &dir.path("out"));
    assert!(matches!(outcome.statuses[0], FileStatus::Failed(_)));
    outcome.done(1);
}

// ---------------------------------------------------------------- batches

#[test]
fn cancel_stops_quickly_and_leaves_nothing() {
    let dir = Dir::new();
    let input = dir.path("noise.mp4");
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=gray:s=512x512:r=30:d=3,noise=alls=100:allf=t+u",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
        ],
        &input,
    );
    // More files than there are workers, so that some never start.
    let files = vec![source(&input); 24];
    let out = dir.path("out");

    let (sender, receiver) = mpsc::channel();
    let started = Instant::now();
    let batch = sticker_engine::start(
        tools(),
        files.clone(),
        settings(Mode::VideoSticker, EmojiFit::Pad, out.clone()),
        move |event| {
            let _ = sender.send(event);
        },
    );
    assert!(
        started.elapsed() < Duration::from_millis(200),
        "start blocked"
    );

    // Wait until an encoder is in the middle of its work.
    let mut seen = Vec::new();
    loop {
        let event = receiver.recv_timeout(Duration::from_secs(60)).unwrap();
        let busy = matches!(
            &event,
            Event::File { status: FileStatus::Running(p), .. } if *p > 0.0
        );
        seen.push(event);
        if busy {
            break;
        }
    }
    let cancelled = Instant::now();
    batch.cancel();
    assert!(cancelled.elapsed() < Duration::from_millis(100));

    let (forward, rest) = mpsc::channel();
    for event in seen {
        forward.send(event).unwrap();
    }
    std::thread::spawn(move || {
        for event in receiver {
            if forward.send(event).is_err() {
                break;
            }
        }
    });
    let outcome = collect(rest, files.len());
    assert!(
        cancelled.elapsed() < Duration::from_secs(10),
        "{:?}",
        cancelled.elapsed()
    );
    let count = outcome
        .statuses
        .iter()
        .filter(|s| **s == FileStatus::Cancelled)
        .count();
    assert!(count >= 18, "{:?}", outcome.statuses);
    // Only finished results remain.
    let left = dir.names("out");
    assert!(
        left.iter().all(|n| !n.starts_with(".sticker-tmp")),
        "{left:?}"
    );
    assert_eq!(
        left.iter().filter(|n| n.ends_with(".webm")).count(),
        files.len() - count
    );
}

#[test]
fn finished_is_sent_even_if_the_receiver_panics() {
    let dir = Dir::new();
    picture("color=red:s=16x16", &dir.path("a.png"));
    picture("color=red:s=16x16", &dir.path("b.png"));
    let files = vec![source(&dir.path("a.png")), source(&dir.path("b.png"))];
    let (sender, receiver) = mpsc::channel();
    let _batch = sticker_engine::start(
        tools(),
        files,
        settings(Mode::StaticSticker, EmojiFit::Pad, dir.path("out")),
        move |event| {
            if matches!(
                event,
                Event::File {
                    index: 0,
                    status: FileStatus::Running(_)
                }
            ) {
                panic!("expected by the test");
            }
            let _ = sender.send(event);
        },
    );
    let outcome = collect(receiver, 2);
    assert!(matches!(outcome.statuses[0], FileStatus::Failed(_)));
    outcome.done(1);
    assert_eq!(
        outcome
            .events
            .iter()
            .filter(|e| matches!(e, Event::Finished))
            .count(),
        1
    );
}
