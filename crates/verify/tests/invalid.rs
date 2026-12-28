//! One broken file per rule; the message has to name the rule.

mod common;

use std::path::PathBuf;

use common::{fails, fails_only, passes, tools, webp, Dir};
use sticker_core::limits::{MAX_STATIC_BYTES, MAX_VIDEO_BYTES, MAX_VIDEO_EMOJI_BYTES};
use sticker_core::OutputKind::{self, StaticEmoji, StaticSticker, VideoEmoji, VideoSticker};
use sticker_core::Tools;

fn read(path: &PathBuf) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

fn find(data: &[u8], needle: &[u8]) -> usize {
    data.windows(needle.len())
        .position(|w| w == needle)
        .expect("bytes to patch")
}

/// Overwrites the duration the container declares, in milliseconds.
fn set_duration(data: &mut [u8], millis: f64) {
    let at = find(data, &[0x44, 0x89, 0x88]) + 3;
    data[at..at + 8].copy_from_slice(&millis.to_be_bytes());
}

/// Grows a WEBM to exactly `len` bytes with a Void element inside the segment.
fn pad_webm(mut data: Vec<u8>, len: u64) -> Vec<u8> {
    let at = find(&data, &[0x18, 0x53, 0x80, 0x67]) + 4;
    assert_eq!(data[at], 0x01, "eight byte segment size");
    let added = len as usize - data.len();
    let size = u64::from_be_bytes(data[at..at + 8].try_into().unwrap()) + added as u64;
    data[at..at + 8].copy_from_slice(&size.to_be_bytes());
    data.push(0xEC);
    let body = (added - 9) as u64 | 1 << 56;
    data.extend(body.to_be_bytes());
    data.resize(len as usize, 0);
    data
}

/// Turns every frame of the only cluster into a Void element. Both have one
/// byte IDs, so nothing moves.
fn drop_frames(data: &mut [u8]) {
    // An EBML size: value and length.
    let size = |data: &[u8], at: usize| {
        let len = data[at].leading_zeros() as usize + 1;
        let first = u64::from(data[at]) & (0xFF >> len);
        let value = data[at + 1..at + len]
            .iter()
            .fold(first, |v, &b| v << 8 | u64::from(b));
        (value as usize, len)
    };
    let cluster = find(data, &[0x1F, 0x43, 0xB6, 0x75]) + 4;
    let (body, len) = size(data, cluster);
    let mut pos = cluster + len;
    let end = pos + body;
    while pos < end {
        let (body, len) = size(data, pos + 1);
        if data[pos] == 0xA3 {
            data[pos] = 0xEC;
        }
        pos += 1 + len + body;
    }
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// Puts a chunk right after the IHDR of a PNG.
fn add_chunk(png: &[u8], kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut chunk = kind.to_vec();
    chunk.extend_from_slice(body);
    let mut out = png[..33].to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk);
    out.extend(crc32(&chunk).to_be_bytes());
    out.extend_from_slice(&png[33..]);
    out
}

#[test]
fn not_a_usable_file() {
    let dir = Dir::new();
    fails_only(&dir.0.join("нет.webm"), VideoSticker, "Файл не найден");
    fails_only(&dir.file("empty.webm", b""), VideoSticker, "Файл пустой");
    fails_only(&dir.0, StaticSticker, "Это не файл");
    let junk = dir.file("junk.webm", b"hello, this is not a video");
    fails_only(&junk, VideoSticker, "неизвестный формат");
}

#[test]
fn tools_that_cannot_start() {
    let dir = Dir::new();
    let png = dir.png("s.png", "512x512", false, "");
    let missing = dir.0.join("no-such-tool");
    let broken = [
        (
            missing.clone(),
            tools().ffprobe,
            "Не удалось запустить ffmpeg",
        ),
        (tools().ffmpeg, missing, "Не удалось запустить ffprobe"),
    ];
    for (ffmpeg, ffprobe, expected) in broken {
        let tools = Tools { ffmpeg, ffprobe };
        let errors = sticker_verify::verify(&tools, &png, StaticSticker).unwrap_err();
        assert!(errors[0].contains(expected), "{errors:?}");
    }
}

#[test]
fn sticker_sides() {
    let dir = Dir::new();
    for size in ["511x400", "513x512", "100x100"] {
        let png = dir.png("s.png", size, false, "");
        fails_only(&png, StaticSticker, "одна сторона должна быть ровно 512");
    }
    let webm = dir.webm("v.webm", "640x480", "30", 3);
    fails_only(&webm, VideoSticker, "Размеры 640×480");
}

#[test]
fn emoji_sides() {
    let dir = Dir::new();
    for size in ["101x100", "100x99", "512x512"] {
        let png = dir.png("e.png", size, false, "");
        fails_only(&png, StaticEmoji, "ровно 100×100");
    }
    let webm = dir.webm("v.webm", "100x96", "30", 3);
    fails_only(&webm, VideoEmoji, "Размеры 100×96");
}

#[test]
fn pixels_not_square() {
    let dir = Dir::new();
    let png = dir.png("s.png", "512x512", false, ",setsar=2");
    fails_only(&png, StaticSticker, "Пиксели не квадратные (2:1)");
    let webm = dir.video("v.webm", "512x512", "30", 3, false, &["-vf", "setsar=2"]);
    fails_only(&webm, VideoSticker, "Пиксели не квадратные (2:1)");
}

#[test]
fn rotation() {
    let dir = Dir::new();
    let webm = dir.webm("v.webm", "100x100", "30", 3);
    let webm = webm.to_str().unwrap();
    let args = ["-display_rotation", "90", "-i", webm, "-c", "copy"];
    fails_only(&dir.ffmpeg("r.webm", &args), VideoEmoji, "поворота");

    // EXIF orientation 6 in a PNG: one TIFF directory with one entry.
    let exif = [
        b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, // header, one entry
        0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, // orientation = 6
        0, 0, 0, 0,
    ];
    let png = read(&dir.png("s.png", "512x512", false, ""));
    let turned = dir.file("t.png", &add_chunk(&png, b"eXIf", &exif));
    fails_only(&turned, StaticSticker, "поворота");
}

#[test]
fn wrong_container() {
    let dir = Dir::new();
    let webm = dir.webm("v.webm", "100x100", "30", 3);
    let webm = webm.to_str().unwrap();

    let mkv = dir.ffmpeg("v.mkv", &["-i", webm, "-c", "copy", "-f", "matroska"]);
    let disguised = dir.file("mkv.webm", &read(&mkv));
    fails(
        &disguised,
        VideoEmoji,
        &["Нужен контейнер WEBM, а по содержимому это MKV"],
    );

    let mp4 = dir.ffmpeg("v.mp4", &["-i", webm, "-c", "copy"]);
    fails(&mp4, VideoEmoji, &["по содержимому это MP4/MOV"]);

    let jpeg = dir.ffmpeg(
        "s.jpg",
        &["-f", "lavfi", "-i", "color=s=512x512", "-frames:v", "1"],
    );
    let disguised = dir.file("jpeg.png", &read(&jpeg));
    fails_only(&disguised, StaticSticker, "по содержимому это JPEG");

    // A picture where a video is expected, and the other way round.
    let png = dir.png("s.png", "100x100", false, "");
    fails(&png, VideoEmoji, &["Нужен контейнер WEBM", "Кодек png"]);
    fails(webm.as_ref(), StaticEmoji, &["Нужен PNG или WEBP"]);
}

#[test]
fn streams_and_codec() {
    let dir = Dir::new();
    let webm = dir.webm("v.webm", "100x100", "30", 15);
    let webm = webm.to_str().unwrap();
    let remux = |name: &str, args: &[&str]| {
        let mut all = vec!["-i", webm];
        all.extend(args);
        dir.ffmpeg(name, &all)
    };

    let two = remux("two.webm", &["-map", "0:v", "-map", "0:v", "-c", "copy"]);
    fails_only(&two, VideoEmoji, "Видеодорожек 2");

    let sound = [
        "-f",
        "lavfi",
        "-i",
        "sine=d=0.4",
        "-c:v",
        "copy",
        "-c:a",
        "libopus",
        "-shortest",
    ];
    fails_only(&remux("a.webm", &sound), VideoEmoji, "звуковая дорожка");

    let subtitles = dir.file("s.vtt", b"WEBVTT\n\n00:00.000 --> 00:00.400\nhi\n");
    let extra = [
        "-i",
        subtitles.to_str().unwrap(),
        "-c",
        "copy",
        "-c:s",
        "webvtt",
    ];
    fails_only(&remux("s.webm", &extra), VideoEmoji, "Лишние потоки");

    let vp8 = remux("vp8.webm", &["-c:v", "libvpx", "-b:v", "50k"]);
    fails_only(&vp8, VideoEmoji, "Кодек vp8, а нужен VP9");
}

#[test]
fn too_long() {
    let dir = Dir::new();
    let webm = dir.webm("91.webm", "100x100", "30", 91);
    fails_only(
        &webm,
        VideoEmoji,
        "Длительность 3,03 с, а можно не больше 3 с",
    );

    // The container understates it: the packets still tell.
    let mut data = read(&webm);
    set_duration(&mut data, 2900.0);
    let short = dir.file("short.webm", &data);
    fails_only(&short, VideoEmoji, "Длительность 3,03 с");

    // Only the container says so.
    let mut data = read(&dir.webm("ok.webm", "100x100", "30", 30));
    set_duration(&mut data, 3002.0);
    let long = dir.file("long.webm", &data);
    fails_only(&long, VideoEmoji, "Длительность 3,002 с");
}

/// A WEBM without a single frame and, patched, without a duration.
#[test]
fn no_duration() {
    let dir = Dir::new();
    let mut data = read(&dir.webm("v.webm", "100x100", "30", 3));
    drop_frames(&mut data);
    set_duration(&mut data, 0.0);
    // The DURATION tag of the track would be the next fallback.
    let tag = find(&data, b"DURATION");
    data[tag] = b'X';
    let path = dir.file("none.webm", &data);
    fails(
        &path,
        VideoEmoji,
        &["Длительность нулевая", "нет ни одного кадра"],
    );
}

#[test]
fn too_fast() {
    let dir = Dir::new();
    let webm = dir.webm("31.webm", "100x100", "31", 62);
    fails_only(&webm, VideoEmoji, "Частота кадров 31,00");
    let webm = dir.webm("60.webm", "100x100", "60", 30);
    fails_only(&webm, VideoEmoji, "Частота кадров 60,");

    // Ten frames at 60 FPS, then slow: the average alone would look fine.
    let burst = "setpts='if(lt(N,10),N/60,10/60+(N-10)/15)/TB'";
    let extra = ["-vf", burst, "-fps_mode", "passthrough"];
    let webm = dir.video("burst.webm", "100x100", "60", 30, false, &extra);
    fails_only(&webm, VideoEmoji, "Частота кадров");
}

#[test]
fn file_size() {
    let dir = Dir::new();
    let check = |name: &str, data: Vec<u8>, kind: OutputKind, over: bool| {
        let path = dir.file(name, &data);
        if over {
            fails_only(&path, kind, "Размер ");
        } else {
            passes(&path, kind);
        }
    };

    for (size, max, kind) in [
        ("512x512", MAX_VIDEO_BYTES, VideoSticker),
        ("100x100", MAX_VIDEO_EMOJI_BYTES, VideoEmoji),
    ] {
        let webm = read(&dir.webm("v.webm", size, "30", 3));
        check("max.webm", pad_webm(webm.clone(), max), kind, false);
        check("over.webm", pad_webm(webm, max + 1), kind, true);
    }

    let png = read(&dir.png("s.png", "512x512", false, ""));
    for (name, len, over) in [
        ("max.png", MAX_STATIC_BYTES, false),
        ("over.png", MAX_STATIC_BYTES + 1, true),
    ] {
        // A private chunk takes 12 bytes besides its body.
        let body = vec![0; len as usize - png.len() - 12];
        let data = add_chunk(&png, b"paDd", &body);
        assert_eq!(data.len() as u64, len);
        check(name, data, StaticSticker, over);
    }
}

#[test]
fn more_than_one_frame() {
    let dir = Dir::new();
    let apng = dir.ffmpeg(
        "a.png",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=512x512:r=10",
            "-frames:v",
            "3",
            "-f",
            "apng",
        ],
    );
    fails_only(&apng, StaticSticker, "анимация (APNG)");

    let animated = dir.file("a.webp", webp::ANIMATED);
    fails_only(&animated, StaticSticker, "анимация (анимированный WEBP)");

    let mut twice = read(&dir.png("s.png", "512x512", false, ""));
    twice.extend(twice.clone());
    let twice = dir.file("twice.png", &twice);
    fails_only(&twice, StaticSticker, "Кадров в картинке: 2");
}

#[test]
fn truncated() {
    let dir = Dir::new();
    let webm = read(&dir.webm("v.webm", "100x100", "30", 30));
    let png = read(&dir.png("s.png", "512x512", false, ""));
    let files: [(&str, &[u8], OutputKind); 3] = [
        ("webm", &webm, VideoEmoji),
        ("png", &png, StaticSticker),
        ("webp", webp::STICKER, StaticSticker),
    ];
    for (name, data, kind) in files {
        for keep in [data.len() - 1, data.len() / 2] {
            let cut = dir.file(&format!("cut.{name}"), &data[..keep]);
            fails(&cut, kind, &["обрезан"]);
        }
    }
}

/// Whole structure, damaged contents: only decoding can tell.
#[test]
fn damaged() {
    let dir = Dir::new();

    let mut png = read(&dir.png("s.png", "512x512", false, ""));
    let at = find(&png, b"IDAT") + 10;
    png[at] ^= 0xFF;
    let png = dir.file("bad.png", &png);
    fails(&png, StaticSticker, &["не декодируется"]);

    // Wipe the header of the second VP9 frame.
    let path = dir.webm("v.webm", "100x100", "30", 10);
    let mut webm = read(&path);
    let output = std::process::Command::new(tools().ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=pos,size",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let second = text.lines().nth(1).expect("a second packet");
    let (size, pos) = second.split_once(',').expect("size,pos");
    let (size, pos): (usize, usize) = (size.parse().unwrap(), pos.parse().unwrap());
    // `pos` points at the block header, the frame is at the block's end.
    let start = pos + find(&webm[pos..], &[0x81]) + 4;
    webm[start..start + size].fill(0);
    let webm = dir.file("bad.webm", &webm);
    fails(&webm, VideoEmoji, &["не декодируется"]);
}

#[test]
fn every_violation_is_reported() {
    let dir = Dir::new();
    let mkv = dir.ffmpeg(
        "all.mkv",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x480:r=60:d=4",
            "-f",
            "lavfi",
            "-i",
            "sine=d=4",
            "-c:v",
            "libvpx",
            "-b:v",
            "2M",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-c:a",
            "libopus",
        ],
    );
    let errors = fails(
        &mkv,
        VideoEmoji,
        &[
            "Размер ",
            "контейнер WEBM",
            "Размеры 640×480",
            "звуковая",
            "Кодек vp8",
            "Длительность 4,",
            "Частота кадров 60,",
        ],
    );
    assert_eq!(errors.len(), 7, "{errors:?}");
}
