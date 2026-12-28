//! Checks a finished file against Telegram's requirements.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use sticker_core::limits::{EMOJI_SIDE, MAX_FPS, MAX_VIDEO_SECS, STICKER_SIDE};
use sticker_core::{process, OutputKind, Tools};

mod container;
use container::{Container, Format};

/// WEBM timestamps are whole milliseconds. A position in time is a timestamp or
/// a timestamp plus a duration, each rounded to the millisecond, so two correct
/// values can differ from the true distance by at most this much. It is applied
/// to the total duration and to the time between any two frames, never
/// accumulated per frame.
const ROUNDING_SECS: f64 = 0.001;

/// Nothing near this size can pass, so it is not read into memory.
const MAX_INSPECTED_BYTES: u64 = 64 * 1024 * 1024;

/// `Err` holds every violated requirement, in Russian, ready to show.
pub fn verify(tools: &Tools, path: &Path, kind: OutputKind) -> Result<(), Vec<String>> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(vec!["Файл не найден".into()]);
        }
        Err(e) => return Err(vec![format!("Не удалось открыть файл: {e}")]),
    };
    if !meta.is_file() {
        return Err(vec!["Это не файл".into()]);
    }
    if meta.len() == 0 {
        return Err(vec!["Файл пустой".into()]);
    }

    let mut errors = Vec::new();
    let max_bytes = kind.max_bytes();
    if meta.len() > max_bytes {
        errors.push(format!(
            "Размер {} КБ ({} байт), а можно не больше {} КБ ({max_bytes} байт)",
            number(meta.len() as f64 / 1024.0, 1),
            meta.len(),
            max_bytes / 1024,
        ));
    }
    if meta.len() > MAX_INSPECTED_BYTES {
        errors.push("Файл слишком большой, остальное не проверялось".into());
        return Err(errors);
    }
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) => {
            errors.push(format!("Не удалось прочитать файл: {e}"));
            return Err(errors);
        }
    };
    let container = container::inspect(&data);
    check_container(&container, kind, &mut errors);
    check_media(tools, path, &container, kind, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn check_container(container: &Container, kind: OutputKind, errors: &mut Vec<String>) {
    let format = container.format;
    let name = format.name();
    if kind.is_video() {
        if format != Format::Webm {
            errors.push(format!("Нужен контейнер WEBM, а по содержимому это {name}"));
        }
    } else {
        match format {
            Format::Png | Format::Webp => {}
            Format::Apng | Format::AnimatedWebp => errors.push(format!(
                "Нужна картинка из одного кадра, а это анимация ({name})"
            )),
            _ => errors.push(format!("Нужен PNG или WEBP, а по содержимому это {name}")),
        }
    }
    if container.truncated {
        errors.push("Файл повреждён: он обрезан".into());
    }
}

/// Everything that needs ffprobe and ffmpeg.
fn check_media(
    tools: &Tools,
    path: &Path,
    container: &Container,
    kind: OutputKind,
    errors: &mut Vec<String>,
) {
    let Some(demuxer) = container.format.demuxer() else {
        return;
    };
    // "file:" keeps a name such as "a:b.webm" from being read as a protocol.
    let mut input = OsString::from("file:");
    input.push(path);

    let probe = match probe(tools, demuxer, &input, kind) {
        Ok(probe) => probe,
        Err(message) => {
            errors.push(message);
            return;
        }
    };
    let streams = probe["streams"].as_array().map_or(&[][..], Vec::as_slice);
    let is_video_stream = |s: &&Value| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_u64() != Some(1)
    };
    let videos = streams.iter().filter(is_video_stream).count();
    let Some(video) = streams.iter().find(is_video_stream) else {
        errors.push("В файле нет видеодорожки".into());
        return;
    };

    check_picture(video, &probe, kind, errors);

    if kind.is_video() {
        if videos > 1 {
            errors.push(format!("Видеодорожек {videos}, а нужна ровно одна"));
        }
        let audio = streams
            .iter()
            .filter(|s| s["codec_type"] == "audio")
            .count();
        if audio > 0 {
            errors.push("Есть звуковая дорожка, а звука быть не должно".into());
        }
        let other = streams.len() - videos - audio;
        if other > 0 {
            errors.push(format!(
                "Лишние потоки ({other}): кроме видео ничего быть не должно"
            ));
        }
        let codec = video["codec_name"].as_str().unwrap_or("неизвестен");
        if codec != "vp9" {
            errors.push(format!("Кодек {codec}, а нужен VP9"));
        }
        check_timing(&probe, video, errors);
    } else {
        let frames = entries(&probe, "frame", &video["index"]).count();
        // Animations and cut files are already reported from the container.
        let animation = matches!(container.format, Format::Apng | Format::AnimatedWebp);
        if frames != 1 && !animation && !container.truncated {
            errors.push(format!("Кадров в картинке: {frames}, а нужен ровно один"));
        }
    }

    // libvpx is the only decoder here that also reads VP9 transparency.
    let alpha = video["codec_name"] == "vp9" && video["tags"]["alpha_mode"] == "1";
    if let Err(message) = decode(tools, demuxer, &input, alpha) {
        // A cut file is already reported, no need to say it twice.
        if !container.truncated {
            errors.push(message);
        }
    }
}

fn probe(
    tools: &Tools,
    demuxer: &str,
    input: &OsString,
    kind: OutputKind,
) -> Result<Value, String> {
    // Frames of a picture show how many there are and whether EXIF rotates it;
    // packets of a video carry the timestamps.
    let extra = if kind.is_video() {
        "-show_packets"
    } else {
        "-show_frames"
    };
    let output = run(
        process::command(&tools.ffprobe)
            .args([
                "-v",
                "error",
                "-of",
                "json",
                "-show_format",
                "-show_streams",
                extra,
            ])
            .args(["-f", demuxer, "-i"])
            .arg(input),
        "ffprobe",
    )?;
    if !output.status.success() {
        return Err(format!("ffprobe не смог прочитать файл{}", detail(&output)));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("Непонятный ответ ffprobe: {e}"))
}

/// Decodes the whole file. ffmpeg often reports damage and still exits with 0,
/// so any message counts.
fn decode(tools: &Tools, demuxer: &str, input: &OsString, alpha: bool) -> Result<(), String> {
    let mut output = decode_run(tools, demuxer, input, alpha)?;
    // A small ffmpeg build may lack libvpx decoding; check the colour alone.
    if alpha && String::from_utf8_lossy(&output.stderr).contains("Unknown decoder") {
        output = decode_run(tools, demuxer, input, false)?;
    }
    if output.status.success() && output.stderr.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Файл повреждён: не декодируется до конца{}",
            detail(&output)
        ))
    }
}

fn decode_run(
    tools: &Tools,
    demuxer: &str,
    input: &OsString,
    alpha: bool,
) -> Result<Output, String> {
    let mut command = process::command(&tools.ffmpeg);
    command.args(["-nostdin", "-v", "error", "-xerror"]);
    command.args(["-err_detect", "crccheck+explode"]);
    if alpha {
        command.args(["-c:v", "libvpx-vp9"]);
    }
    command.args(["-f", demuxer, "-i"]).arg(input);
    command.args(["-map", "0:v", "-f", "null", "-"]);
    run(&mut command, "ffmpeg")
}

/// `wait_with_output` reads stdout and stderr together, so neither pipe can
/// fill up.
fn run(command: &mut Command, name: &str) -> Result<Output, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|child| {
            process::adopt(&child);
            child.wait_with_output()
        })
        .map_err(|e| format!("Не удалось запустить {name}: {e}"))
}

/// First line of the tool's complaint, in brackets.
fn detail(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    match text.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(line) => {
            // Drop ffmpeg's "[png @ 0x9bd05038] " in front.
            let line = match line.split_once("] ") {
                Some((head, rest)) if head.starts_with('[') => rest,
                _ => line,
            };
            format!(" ({})", line.chars().take(200).collect::<String>())
        }
        None => String::new(),
    }
}

/// Packets or frames of one stream.
fn entries<'a>(probe: &'a Value, kind: &str, stream: &'a Value) -> impl Iterator<Item = &'a Value> {
    probe[format!("{kind}s")]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |e| e["stream_index"] == *stream)
}

/// Dimensions, pixel shape and rotation.
fn check_picture(video: &Value, probe: &Value, kind: OutputKind, errors: &mut Vec<String>) {
    let width = video["width"].as_u64().unwrap_or(0);
    let height = video["height"].as_u64().unwrap_or(0);
    if width == 0 || height == 0 {
        errors.push("Не удалось определить размеры картинки".into());
    } else if kind.is_emoji() {
        let side = u64::from(EMOJI_SIDE);
        if (width, height) != (side, side) {
            errors.push(format!(
                "Размеры {width}×{height}, а эмодзи должен быть ровно {side}×{side}"
            ));
        }
    } else {
        let side = u64::from(STICKER_SIDE);
        if width.max(height) != side {
            errors.push(format!(
                "Размеры {width}×{height}, а одна сторона должна быть ровно {side}, другая не больше"
            ));
        }
    }

    // "0:1" and "N/A" mean unspecified, which players treat as square.
    if let Some(sar) = video["sample_aspect_ratio"].as_str() {
        if let Some((num, den)) = sar.split_once(':') {
            if num != den && num != "0" && den != "0" {
                errors.push(format!("Пиксели не квадратные ({sar}), а нужны 1:1"));
            }
        }
    }

    let frames = entries(probe, "frame", &video["index"]);
    let rotation = std::iter::once(video)
        .chain(frames)
        .flat_map(|v| v["side_data_list"].as_array().into_iter().flatten())
        .find(|side| is_turned(side));
    let tag = video["tags"]["rotate"].as_str().filter(|&r| r != "0");
    if rotation.is_some() || tag.is_some() {
        let degrees = rotation
            .and_then(|r| r["rotation"].as_i64())
            .map(|d| d.to_string())
            .or_else(|| tag.map(str::to_owned));
        let degrees = degrees.map_or(String::new(), |d| format!(" ({d}°)"));
        errors.push(format!(
            "Есть метаданные поворота или отражения{degrees}, а их быть не должно"
        ));
    }
}

/// True for a display matrix that rotates or mirrors the picture.
fn is_turned(side_data: &Value) -> bool {
    let Some(matrix) = side_data["displaymatrix"].as_str() else {
        return false;
    };
    // Three rows of "index: a b c"; the upper left 2×2 block turns the picture.
    let cells: Vec<i64> = matrix
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    match cells[..] {
        [a, b, _, c, d, ..] => !(a > 0 && d > 0 && b == 0 && c == 0),
        _ => true,
    }
}

/// Duration and frame rate of a video, from packet timestamps.
fn check_timing(probe: &Value, video: &Value, errors: &mut Vec<String>) {
    let seconds = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let mut packets: Vec<(f64, Option<f64>)> = entries(probe, "packet", &video["index"])
        .filter_map(|p| {
            let time = seconds(&p["pts_time"]).or_else(|| seconds(&p["dts_time"]))?;
            Some((time, seconds(&p["duration_time"])))
        })
        .collect();
    packets.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut from_packets = 0.0;
    if let (Some(&(first, _)), Some(&(last, duration))) = (packets.first(), packets.last()) {
        // Without its own duration the last frame lasts as long as the one before.
        let previous = packets.len().checked_sub(2).map(|i| last - packets[i].0);
        from_packets = last - first + duration.or(previous).unwrap_or(0.0);
    }
    let from_container = seconds(&probe["format"]["duration"])
        .or_else(|| tag_seconds(&video["tags"]["DURATION"]))
        .unwrap_or(0.0);
    let duration = from_packets.max(from_container);
    // Half a microsecond absorbs binary fractions such as 3.0 + 0.001.
    if duration <= 0.0 {
        errors.push("Длительность нулевая или неизвестна".into());
    } else if duration > MAX_VIDEO_SECS + ROUNDING_SECS + 5e-7 {
        errors.push(format!(
            "Длительность {} с, а можно не больше {MAX_VIDEO_SECS} с",
            above(duration, MAX_VIDEO_SECS)
        ));
    }

    if packets.is_empty() {
        errors.push("В видео нет ни одного кадра".into());
    } else if let Some(fps) = too_fast(&packets) {
        errors.push(format!(
            "Частота кадров {} в секунду, а можно не больше {MAX_FPS}",
            above(fps, MAX_FPS)
        ));
    }
}

/// The frame rate if some stretch of the video plays faster than allowed:
/// frames `i` and `j` must be at least `(j - i) / MAX_FPS` apart.
fn too_fast(packets: &[(f64, Option<f64>)]) -> Option<f64> {
    // How far frame `n` is behind the fastest allowed schedule. It must never
    // drop below an earlier value by more than the rounding error.
    let mut latest = f64::MIN;
    let broken = packets.iter().enumerate().any(|(n, &(time, _))| {
        let lag = time - n as f64 / MAX_FPS;
        latest = latest.max(lag);
        latest - lag > ROUNDING_SECS + 5e-7
    });
    if !broken {
        return None;
    }
    // Report the average if it is already too high, otherwise the worst gap.
    let intervals = (packets.len() - 1) as f64;
    let average = intervals / (packets[packets.len() - 1].0 - packets[0].0);
    if average > MAX_FPS {
        return Some(average);
    }
    let gap = packets
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .fold(f64::MAX, f64::min);
    Some(1.0 / gap)
}

/// Matroska's "00:00:03.000000000".
fn tag_seconds(tag: &Value) -> Option<f64> {
    tag.as_str()?.split(':').try_fold(0.0, |total, part| {
        Some(total * 60.0 + part.parse::<f64>().ok()?)
    })
}

/// A number with a decimal comma.
fn number(value: f64, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', ",")
}

/// Two decimals, or three when two would look like the limit itself.
fn above(value: f64, limit: f64) -> String {
    if !value.is_finite() {
        return "бесконечная".into();
    }
    let digits = if value - limit < 0.005 { 3 } else { 2 };
    number(value, digits)
}
