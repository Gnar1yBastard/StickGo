//! What ffprobe can tell about a source file.

use crate::proc::{self, RunError};
use serde_json::Value;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use sticker_core::{process, MediaKind, Tools};

#[derive(Debug, Clone)]
pub struct Info {
    pub media: MediaKind,
    /// Size of a decoded frame after ffmpeg has applied the rotation.
    pub frame_width: u32,
    pub frame_height: u32,
    /// Pixel aspect ratio of that rotated frame.
    pub sar: f64,
    pub codec: String,
    pub has_alpha: bool,
    /// RGB, palette or gray pixels, as opposed to YUV.
    pub rgb: bool,
    /// Duration written in the file, if any.
    pub duration: Option<f64>,
    /// The file name must not be read as a `%d` sequence pattern.
    literal_name: bool,
}

impl Info {
    /// Size as a viewer sees it: rotated, with square pixels.
    pub fn display_size(&self) -> (u32, u32) {
        let width = (f64::from(self.frame_width) * self.sar).round().max(1.0);
        (width.min(f64::from(u32::MAX)) as u32, self.frame_height)
    }
}

#[derive(Debug)]
pub enum ProbeError {
    Cancelled,
    /// Russian, shown to the user.
    Bad(String),
}

impl From<RunError> for ProbeError {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Cancelled => Self::Cancelled,
            RunError::Failed(ref stderr) if stderr.contains("Invalid data") => {
                Self::Bad("Файл повреждён или это не картинка и не видео".into())
            }
            other => Self::Bad(proc::explain(&other)),
        }
    }
}

/// `file:` keeps ffmpeg from reading `name:with:colons` as a protocol.
pub fn file_url(path: &Path) -> OsString {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut url = OsString::from("file:");
    url.push(absolute);
    url
}

fn has_percent(path: &Path) -> bool {
    path.as_os_str().to_string_lossy().contains('%')
}

/// Appends the input arguments for `path` to an ffmpeg or ffprobe command.
pub fn add_input(cmd: &mut Command, path: &Path, info: &Info) {
    if info.literal_name {
        cmd.args(["-pattern_type", "none"]);
    }
    // There is no software AV1 decoder in the macOS build. The Windows one
    // has dav1d, which needs no hardware.
    if cfg!(target_os = "macos") && info.codec == "av1" {
        cmd.args(["-hwaccel", "auto"]);
    }
    cmd.arg("-i").arg(file_url(path));
}

pub fn is_heic(path: &Path) -> bool {
    matches!(extension(path).as_str(), "heic" | "heif")
}

/// HEIC is stored as tiles that ffmpeg puts together only in a plain decode,
/// without any filter of ours. Returns the whole, already rotated picture as PNG.
pub fn decode_heic(tools: &Tools, path: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, ProbeError> {
    let mut cmd = process::command(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-i"]);
    cmd.arg(file_url(path));
    cmd.args(["-frames:v", "1", "-c:v", "png", "-f", "rawvideo", "pipe:1"]);
    Ok(proc::run(cmd, cancel, None)?)
}

fn probe_heic(tools: &Tools, path: &Path, cancel: &AtomicBool) -> Result<Info, ProbeError> {
    let png = decode_heic(tools, path, cancel)?;
    let bad = || ProbeError::Bad("Не удалось прочитать HEIC: файл повреждён".into());
    // The PNG header: width, height, bit depth, colour type.
    let header = png.get(..26).ok_or_else(bad)?;
    let side = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    Ok(Info {
        media: MediaKind::Image,
        frame_width: side(16),
        frame_height: side(20),
        sar: 1.0,
        codec: "heic".into(),
        has_alpha: matches!(header[25], 4 | 6),
        rgb: true,
        duration: None,
        literal_name: false,
    })
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_animated_webp(path: &Path) -> bool {
    let mut head = [0u8; 21];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head[..4] == b"RIFF"
        && &head[8..16] == b"WEBPVP8X"
        && head[20] & 0x02 != 0
}

fn ffprobe(tools: &Tools) -> Command {
    let mut cmd = process::command(&tools.ffprobe);
    cmd.args(["-v", "error", "-select_streams", "v:0"]);
    cmd
}

/// A number that ffprobe may write as a string.
fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .filter(|v| v.is_finite())
}

/// `HH:MM:SS.fraction`, the Matroska `DURATION` tag.
fn clock(text: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in text.split(':') {
        total = total * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Some(total)
}

fn ratio(text: &str) -> Option<f64> {
    let (a, b) = text.split_once(':')?;
    let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
    (a > 0.0 && b > 0.0).then_some(a / b)
}

fn tag<'a>(stream: &'a Value, name: &str) -> Option<&'a str> {
    stream["tags"]
        .as_object()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, value)| value.as_str())
}

fn rotation(node: &Value) -> Option<f64> {
    node["side_data_list"]
        .as_array()?
        .iter()
        .find_map(|data| number(&data["rotation"]))
}

fn pixels_have_alpha(format: &str) -> bool {
    [
        "rgba", "bgra", "argb", "abgr", "yuva", "gbrap", "ya8", "ya16", "pal8",
    ]
    .iter()
    .any(|prefix| format.starts_with(prefix))
}

fn pixels_are_rgb(format: &str) -> bool {
    [
        "rgb", "bgr", "argb", "abgr", "gbr", "pal8", "gray", "ya8", "ya16", "mono", "0rgb", "0bgr",
    ]
    .iter()
    .any(|prefix| format.starts_with(prefix))
}

pub fn probe(tools: &Tools, path: &Path, cancel: &AtomicBool) -> Result<Info, ProbeError> {
    let bad = |text: &str| ProbeError::Bad(text.into());
    let meta = std::fs::metadata(path).map_err(|_| bad("Файл не найден или нет доступа"))?;
    if !meta.is_file() {
        return Err(bad("Это не файл"));
    }
    if meta.len() == 0 {
        return Err(bad("Файл пустой"));
    }
    let extension = extension(path);
    if is_heic(path) {
        return probe_heic(tools, path, cancel);
    }

    let animated_webp = is_animated_webp(path);
    let webp_unsupported = || bad("Эта сборка ffmpeg не умеет читать анимированный WEBP");
    let literal_name = has_percent(path);
    let mut cmd = ffprobe(tools);
    if literal_name {
        cmd.args(["-pattern_type", "none"]);
    }
    cmd.args(["-of", "json", "-read_intervals", "%+#16", "-show_entries"]);
    cmd.arg(
        "format=format_name,duration:\
         stream=codec_name,width,height,pix_fmt,nb_frames,duration,sample_aspect_ratio:\
         stream_tags:stream_side_data=rotation:\
         frame=width,height,pix_fmt,sample_aspect_ratio:frame_side_data=rotation",
    );
    cmd.arg("-i").arg(file_url(path));
    let output = match proc::run(cmd, cancel, None) {
        Ok(output) => output,
        Err(RunError::Failed(_)) if animated_webp => return Err(webp_unsupported()),
        Err(error) => return Err(error.into()),
    };
    let json: Value =
        serde_json::from_slice(&output).map_err(|_| bad("Не удалось прочитать файл"))?;

    let stream = &json["streams"][0];
    if stream.is_null() {
        return Err(bad("В файле нет ни картинки, ни видео"));
    }
    // ffprobe cannot decode AV1 here, ffmpeg can with hardware help.
    let no_decoder = stream["codec_name"] == "av1";
    let frame = json["frames"]
        .as_array()
        .and_then(|frames| frames.iter().find(|f| f["width"].as_u64().unwrap_or(0) > 0))
        .or(no_decoder.then_some(stream))
        .ok_or_else(|| {
            if animated_webp {
                webp_unsupported()
            } else {
                bad("Не удалось прочитать кадры: файл повреждён или формат не поддерживается")
            }
        })?;
    let side = |value: &Value| {
        value
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0)
    };
    let (mut width, mut height) = (side(&frame["width"]), side(&frame["height"]));
    if width == 0 || height == 0 {
        return Err(bad("Не удалось определить размер картинки"));
    }

    let mut sar = stream["sample_aspect_ratio"]
        .as_str()
        .and_then(ratio)
        .or_else(|| frame["sample_aspect_ratio"].as_str().and_then(ratio))
        .unwrap_or(1.0)
        .clamp(0.01, 100.0);
    let turn = rotation(stream).or_else(|| rotation(frame)).unwrap_or(0.0);
    if (turn.round().abs() as i64) % 180 == 90 {
        std::mem::swap(&mut width, &mut height);
        sar = 1.0 / sar;
    }

    let codec = stream["codec_name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let pixels = frame["pix_fmt"]
        .as_str()
        .or_else(|| stream["pix_fmt"].as_str())
        .unwrap_or_default();
    let has_alpha = pixels_have_alpha(pixels) || tag(stream, "alpha_mode") == Some("1");

    let format = json["format"]["format_name"].as_str().unwrap_or_default();
    let counted = matches!(format, "gif" | "apng" | "webp_anim");
    let still = format.ends_with("_pipe") || format == "image2" || extension == "avif";
    let media = if counted {
        let frames = match number(&stream["nb_frames"]) {
            Some(n) => n as u64,
            None => count_packets(tools, path, literal_name, cancel)?,
        };
        if frames > 1 {
            MediaKind::Animated
        } else {
            MediaKind::Image
        }
    } else if still && !(extension == "avif" && number(&stream["nb_frames"]).unwrap_or(1.0) > 1.0) {
        if animated_webp && format != "webp_anim" {
            return Err(webp_unsupported());
        }
        MediaKind::Image
    } else {
        MediaKind::Animated
    };

    let duration = number(&stream["duration"])
        .or_else(|| tag(stream, "DURATION").and_then(clock))
        .filter(|d| *d > 0.0)
        .or_else(|| {
            // Containers without a per-stream value: trust the timestamps,
            // the container duration may belong to the audio.
            timeline_of(tools, path, literal_name, cancel)
                .ok()
                .map(|t| t.duration)
        })
        .or_else(|| number(&json["format"]["duration"]).filter(|d| *d > 0.0))
        .filter(|_| media == MediaKind::Animated);

    Ok(Info {
        media,
        frame_width: width,
        frame_height: height,
        sar,
        codec,
        has_alpha,
        rgb: pixels_are_rgb(pixels),
        duration,
        literal_name: literal_name && format == "image2",
    })
}

fn count_packets(
    tools: &Tools,
    path: &Path,
    literal_name: bool,
    cancel: &AtomicBool,
) -> Result<u64, ProbeError> {
    let mut cmd = ffprobe(tools);
    if literal_name {
        cmd.args(["-pattern_type", "none"]);
    }
    cmd.args(["-count_packets", "-show_entries", "stream=nb_read_packets"]);
    cmd.args(["-of", "csv=p=0", "-i"]).arg(file_url(path));
    let output = proc::run(cmd, cancel, None)?;
    Ok(String::from_utf8_lossy(&output)
        .split(|c: char| !c.is_ascii_digit())
        .find_map(|s| s.parse().ok())
        .unwrap_or(0))
}

/// Timing measured from the packets of the video stream.
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    /// From the first frame to the end of the last one, seconds.
    pub duration: f64,
    /// Frames per second if they are evenly spaced, `None` for a variable rate.
    pub rate: Option<f64>,
}

pub fn timeline(
    tools: &Tools,
    path: &Path,
    info: &Info,
    cancel: &AtomicBool,
) -> Result<Timeline, ProbeError> {
    timeline_of(tools, path, info.literal_name, cancel)
}

fn timeline_of(
    tools: &Tools,
    path: &Path,
    literal_name: bool,
    cancel: &AtomicBool,
) -> Result<Timeline, ProbeError> {
    let mut cmd = ffprobe(tools);
    if literal_name {
        cmd.args(["-pattern_type", "none"]);
    }
    cmd.args([
        "-show_entries",
        "packet=pts_time,dts_time,duration_time,flags",
    ]);
    cmd.args(["-of", "compact=p=0", "-i"]).arg(file_url(path));
    let output = proc::run(cmd, cancel, None)?;

    // (timestamp, duration)
    let mut packets: Vec<(f64, Option<f64>)> = Vec::new();
    for line in String::from_utf8_lossy(&output).lines() {
        let (mut pts, mut dts, mut length, mut discard) = (None, None, None, false);
        for field in line.split('|') {
            match field.split_once('=') {
                Some(("pts_time", v)) => pts = v.parse::<f64>().ok(),
                Some(("dts_time", v)) => dts = v.parse::<f64>().ok(),
                Some(("duration_time", v)) => length = v.parse::<f64>().ok().filter(|d| *d > 0.0),
                Some(("flags", v)) => discard = v.contains('D'),
                _ => {}
            }
        }
        if let Some(time) = pts.or(dts).filter(|_| !discard) {
            packets.push((time, length));
        }
    }
    packets.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (Some(&(first, _)), Some(&(last, last_length))) = (packets.first(), packets.last()) else {
        return Err(ProbeError::Bad("В файле нет кадров".into()));
    };
    let gaps = packets.len() - 1;
    let mean = if gaps > 0 {
        (last - first) / gaps as f64
    } else {
        0.0
    };
    let tail = last_length.or((mean > 0.0).then_some(mean)).unwrap_or(0.04);
    // Millisecond containers round 1/30 s to 33 or 34 ms.
    let tolerance = (mean * 0.02).max(0.0015);
    // The last frame counts: two frames of 0.4 s and 0.6 s are not 2.5 FPS.
    let even = (tail - mean).abs() <= tolerance
        && packets
            .windows(2)
            .all(|w| ((w[1].0 - w[0].0) - mean).abs() <= tolerance);
    let rate = match (gaps, even && mean > 0.0) {
        (0, _) => Some(1.0 / tail),
        (_, true) => Some(1.0 / mean),
        (_, false) => None,
    };
    Ok(Timeline {
        duration: last - first + tail,
        rate,
    })
}
