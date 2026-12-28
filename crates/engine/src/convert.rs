//! One source into one PNG or WEBM in a temporary file.

use crate::probe::{self, Info, ProbeError, Timeline};
use crate::proc::{self, RunError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use sticker_core::{limits, process, EmojiFit, OutputKind, Tools};

#[derive(Debug)]
pub enum Failure {
    Cancelled,
    /// Russian, shown to the user.
    Message(String),
}

impl From<RunError> for Failure {
    fn from(error: RunError) -> Self {
        match error {
            RunError::Cancelled => Self::Cancelled,
            other => Self::Message(proc::explain(&other)),
        }
    }
}

impl From<ProbeError> for Failure {
    fn from(error: ProbeError) -> Self {
        match error {
            ProbeError::Cancelled => Self::Cancelled,
            ProbeError::Bad(text) => Self::Message(text),
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::Message(match error.kind() {
            std::io::ErrorKind::PermissionDenied => "Нет доступа к папке для результатов".into(),
            std::io::ErrorKind::StorageFull => "Не хватает места на диске".into(),
            _ => "Не удалось записать результат".into(),
        })
    }
}

pub struct Job<'a> {
    pub tools: &'a Tools,
    pub source: &'a Path,
    pub kind: OutputKind,
    pub fit: EmojiFit,
    /// Threads for one encoder.
    pub threads: usize,
    pub cancel: &'a AtomicBool,
}

/// A file that is removed unless it has been published.
pub struct TempFile(pub PathBuf);

impl TempFile {
    /// Hidden, with the real extension, and without anything taken from the
    /// source name.
    pub fn in_folder(folder: &Path, extension: &str) -> Self {
        Self(folder.join(format!(".sticker-tmp-{}.{extension}", unique())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        crate::naming::remove_temp(&self.0);
    }
}

fn unique() -> String {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    format!(
        "{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

// ---------------------------------------------------------------- geometry

/// The longer side becomes `side`; the other keeps the proportion.
fn fit_inside(width: u32, height: u32, side: u32, even: bool) -> (u32, u32) {
    let longer = f64::from(width.max(height));
    let scale = |v: u32| {
        let exact = f64::from(v) * f64::from(side) / longer;
        let rounded = if even {
            (exact / 2.0).round() as u32 * 2
        } else {
            exact.round() as u32
        };
        rounded.clamp(if even { 2 } else { 1 }, side)
    };
    if width >= height {
        (side, scale(height))
    } else {
        (scale(width), side)
    }
}

/// The centred part of the frame that looks square on screen.
fn center_square(info: &Info) -> (u32, u32) {
    let shown = f64::from(info.frame_width) * info.sar;
    let side = shown.min(f64::from(info.frame_height));
    let width = (side / info.sar).round() as u32;
    (
        width.clamp(1, info.frame_width),
        (side.round() as u32).clamp(1, info.frame_height),
    )
}

/// The `-vf` chain, and whether its result has an alpha channel.
fn filters(info: &Info, kind: OutputKind, fit: EmojiFit) -> (String, bool) {
    const FLAGS: &str = "flags=lanczos+accurate_rnd+full_chroma_int+full_chroma_inp";
    let video = kind.is_video();
    let side = if kind.is_emoji() {
        limits::EMOJI_SIDE
    } else {
        limits::STICKER_SIDE
    };
    let (display_width, display_height) = info.display_size();

    let crop = kind.is_emoji() && fit == EmojiFit::Crop;
    let (width, height) = if crop {
        (side, side)
    } else {
        fit_inside(display_width, display_height, side, video)
    };
    let pad = kind.is_emoji() && !crop && (width, height) != (side, side);
    let alpha = info.has_alpha || pad;

    let mut chain: Vec<String> = Vec::new();
    // Scaling straight alpha bleeds the colour of invisible pixels into edges.
    if info.has_alpha {
        chain.push("format=gbrap,premultiply=inplace=1".into());
    }
    if crop {
        let (w, h) = center_square(info);
        chain.push(format!("crop={w}:{h}:exact=1"));
    }
    // RGB sources are converted with BT.601, which is also tagged on the output.
    let matrix = if video && (info.has_alpha || info.rgb) {
        ":out_color_matrix=bt601"
    } else {
        ""
    };
    let range = if video { ":out_range=tv" } else { "" };
    if info.has_alpha {
        chain.push(format!("scale={width}:{height}:{FLAGS}"));
        chain.push("unpremultiply=inplace=1".into());
        if video {
            chain.push(format!("scale={FLAGS}{matrix}{range}"));
            chain.push("format=yuva420p".into());
        }
    } else {
        chain.push(format!("scale={width}:{height}:{FLAGS}{matrix}{range}"));
        if video {
            chain.push(
                if pad {
                    "format=yuva420p"
                } else {
                    "format=yuv420p"
                }
                .into(),
            );
        }
    }
    if pad {
        if !video {
            chain.push("format=gbrap".into());
        }
        // Chroma subsampling allows only even offsets.
        let offset = |v: u32| {
            if video {
                ((side - v) / 2) & !1
            } else {
                (side - v) / 2
            }
        };
        chain.push(format!(
            "pad={side}:{side}:{}:{}:color=black@0",
            offset(width),
            offset(height)
        ));
    }
    if !video {
        chain.push(if alpha { "format=rgba" } else { "format=rgb24" }.into());
    }
    chain.push("setsar=1".into());
    (chain.join(","), alpha)
}

fn ffmpeg(job: &Job) -> Command {
    let mut cmd = process::command(&job.tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-nostats", "-v", "error", "-y"]);
    cmd
}

/// ffmpeg's own VP8/VP9 decoders drop the alpha channel.
fn add_source(cmd: &mut Command, job: &Job, info: &Info) {
    if info.has_alpha {
        match info.codec.as_str() {
            "vp9" => {
                cmd.args(["-c:v", "libvpx-vp9"]);
            }
            "vp8" => {
                cmd.args(["-c:v", "libvpx"]);
            }
            _ => {}
        }
    }
    // Decoding and filtering take their share of the cores, like the encoder.
    let threads = job.threads.to_string();
    cmd.args(["-filter_threads", &threads, "-threads", &threads]);
    probe::add_input(cmd, job.source, info);
    cmd.args(["-map", "0:v:0", "-an", "-sn", "-dn"]);
    cmd.args(["-map_metadata", "-1", "-map_chapters", "-1"]);
}

// ---------------------------------------------------------------- still images

/// Drops EXIF (which may hold the place a photo was taken) and text chunks.
/// The colour profile stays.
fn strip_png(png: &[u8]) -> Vec<u8> {
    const SIGNATURE: usize = 8;
    let mut clean = png[..png.len().min(SIGNATURE)].to_vec();
    let mut at = SIGNATURE;
    while at + 12 <= png.len() {
        let length = u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize;
        let end = at.saturating_add(length).saturating_add(12);
        if end > png.len() {
            break;
        }
        let kind = &png[at + 4..at + 8];
        if ![b"eXIf", b"tEXt", b"zTXt", b"iTXt", b"tIME"]
            .iter()
            .any(|k| kind == *k)
        {
            clean.extend_from_slice(&png[at..end]);
        }
        at = end;
    }
    clean
}

/// Ways to make a PNG smaller, mildest first. Dimensions never change.
fn colour_steps(alpha: bool) -> Vec<Option<String>> {
    let mut steps = vec![None];
    if alpha {
        // Fewer colour levels, soft transparency edges stay.
        for mask in [0xfc, 0xf8, 0xf0] {
            let level = format!("bitand(val\\,{mask})");
            steps.push(Some(format!(
                "format=rgba,lutrgb=r='{level}':g='{level}':b='{level}'"
            )));
        }
    }
    // A palette from ffmpeg has only fully transparent or opaque entries.
    for colours in [256, 128, 64, 32, 16] {
        steps.push(Some(format!(
            "split[a][b];[a]palettegen=max_colors={colours}:reserve_transparent={}[p];\
             [b][p]paletteuse=alpha_threshold=128",
            u8::from(alpha)
        )));
    }
    steps
}

pub fn still(job: &Job, folder: &Path) -> Result<(TempFile, u64), Failure> {
    if !probe::is_heic(job.source) {
        return still_from(job, folder);
    }
    // Two steps: put the tiles together first, then treat it like any picture.
    let png = strip_png(&probe::decode_heic(job.tools, job.source, job.cancel)?);
    let decoded = TempFile::in_folder(&std::env::temp_dir(), "png");
    std::fs::File::create_new(&decoded.0)?.write_all(&png)?;
    still_from(
        &Job {
            source: &decoded.0,
            ..*job
        },
        folder,
    )
}

fn still_from(job: &Job, folder: &Path) -> Result<(TempFile, u64), Failure> {
    let info = probe::probe(job.tools, job.source, job.cancel)?;
    let (chain, alpha) = filters(&info, job.kind, job.fit);
    let limit = job.kind.max_bytes();
    let mut smallest = u64::MAX;
    for step in colour_steps(alpha) {
        let mut cmd = ffmpeg(job);
        add_source(&mut cmd, job, &info);
        let graph = match step {
            None => chain.clone(),
            Some(step) => format!("{chain},{step}"),
        };
        cmd.arg("-vf").arg(graph);
        cmd.args(["-frames:v", "1", "-c:v", "png", "-fflags", "+bitexact"]);
        // The raw muxer passes the PNG through; the embedded ffmpeg has no pipe muxer for it.
        cmd.args(["-flags:v", "+bitexact", "-f", "rawvideo", "pipe:1"]);
        let png = strip_png(&proc::run(cmd, job.cancel, None)?);
        if png.len() <= 8 {
            return Err(Failure::Message(
                "Не удалось получить картинку из файла".into(),
            ));
        }
        let bytes = png.len() as u64;
        smallest = smallest.min(bytes);
        if bytes <= limit {
            let temp = TempFile::in_folder(folder, job.kind.extension());
            std::fs::File::create_new(&temp.0)?.write_all(&png)?;
            return Ok((temp, bytes));
        }
    }
    Err(Failure::Message(format!(
        "Картинка не помещается в {} КБ даже с 16 цветами (получается {} КБ)",
        limit / 1024,
        smallest.div_ceil(1024)
    )))
}

// ---------------------------------------------------------------- video

/// Longest output: 89 frames at 30 FPS, safely under three seconds.
const TARGET_SECS: f64 = 89.0 / 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    /// How many times faster than the source.
    speed: f64,
    /// Output frames per second.
    fps: f64,
    frames: u32,
}

impl Pace {
    fn seconds(&self) -> f64 {
        f64::from(self.frames) / self.fps
    }
}

/// Speed, frame rate and frame count for a source, at no more than `cap` FPS.
fn pace(timeline: Timeline, cap: f64) -> Pace {
    let duration = timeline.duration.max(0.001);
    let speed = if duration > TARGET_SECS + 0.0005 {
        duration / TARGET_SECS
    } else {
        1.0
    };
    let length = duration.min(TARGET_SECS);
    // A variable rate is resampled to the highest allowed one.
    let wanted = timeline.rate.map_or(cap, |r| r * speed).min(cap);
    // The last frame counts towards the duration: never more than 3 s in all.
    let most = (limits::MAX_VIDEO_SECS * wanted + 1e-9).floor();
    let frames = (length * wanted).round().min(most).max(1.0) as u32;
    // A sped-up clip fills the target exactly; a short one keeps its rate.
    let fps = if speed > 1.0 || most < 1.0 {
        (f64::from(frames) / length).min(cap)
    } else {
        wanted
    };
    Pace { speed, fps, frames }
}

#[derive(Clone, Copy)]
enum Rate {
    /// Constant quality, one pass.
    Quality(u32),
    /// Average bit rate, bits per second.
    Bits(u64),
}

struct Video<'a, 'j> {
    job: &'a Job<'j>,
    info: Info,
    chain: String,
    alpha: bool,
    temp: TempFile,
    /// Progress reached so far; each encode takes part of what is left.
    done: f32,
    progress: &'a mut dyn FnMut(f32),
}

impl Video<'_, '_> {
    fn pass(
        &mut self,
        pace: Pace,
        rate: Rate,
        pass: Option<(u8, &Path)>,
        share: f32,
    ) -> Result<(), Failure> {
        let mut cmd = ffmpeg(self.job);
        add_source(&mut cmd, self.job, &self.info);
        // The whole clip is squeezed in time. The last frame is held so that
        // the requested count is always there; `-frames:v` ends the output.
        cmd.arg("-vf").arg(format!(
            "setpts=(PTS-STARTPTS)/{:.9},fps={:.6},tpad=stop_mode=clone:stop={},{}",
            pace.speed, pace.fps, pace.frames, self.chain
        ));
        cmd.arg("-frames:v").arg(pace.frames.to_string());
        cmd.args(["-c:v", "libvpx-vp9", "-pix_fmt"]);
        cmd.arg(if self.alpha { "yuva420p" } else { "yuv420p" });
        if self.info.rgb || self.info.has_alpha {
            cmd.args(["-colorspace", "smpte170m", "-color_range", "tv"]);
        }
        cmd.args(["-deadline", "good", "-row-mt", "1"]);
        cmd.arg("-threads").arg(self.job.threads.to_string());
        cmd.args([
            "-cpu-used",
            if matches!(pass, Some((1, _))) {
                "4"
            } else {
                "2"
            },
        ]);
        match rate {
            Rate::Quality(crf) => cmd.arg("-crf").arg(crf.to_string()).args(["-b:v", "0"]),
            Rate::Bits(bits) => cmd.arg("-b:v").arg(bits.to_string()),
        };
        if let Some((number, log)) = pass {
            cmd.arg("-pass").arg(number.to_string());
            cmd.arg("-passlogfile").arg(log);
        }
        cmd.args(["-fflags", "+bitexact", "-flags:v", "+bitexact"]);
        cmd.args(["-progress", "pipe:1", "-stats_period", "0.1"]);
        if matches!(pass, Some((1, _))) {
            cmd.args(["-f", "null", "-"]);
        } else {
            cmd.args(["-f", "webm"]).arg(probe::file_url(&self.temp.0));
        }

        let start = self.done;
        let span = (0.99 - start) * share;
        let progress = &mut *self.progress;
        let mut on_line = |line: &str| {
            if let Some(frame) = line
                .strip_prefix("frame=")
                .and_then(|v| v.trim().parse::<u32>().ok())
            {
                let part = (frame as f32 / pace.frames as f32).min(1.0);
                progress(start + span * part);
            }
        };
        proc::run(cmd, self.job.cancel, Some(&mut on_line))?;
        self.done = start + span;
        (self.progress)(self.done);
        Ok(())
    }

    fn size(&self) -> Result<u64, Failure> {
        Ok(std::fs::metadata(&self.temp.0)?.len())
    }

    fn two_pass(&mut self, pace: Pace, bits: u64) -> Result<u64, Failure> {
        let prefix = std::env::temp_dir().join(format!("sticker-pass-{}", unique()));
        let result = self
            .pass(pace, Rate::Bits(bits), Some((1, &prefix)), 0.2)
            .and_then(|()| self.pass(pace, Rate::Bits(bits), Some((2, &prefix)), 0.4));
        let mut log = prefix.into_os_string();
        log.push("-0.log");
        let _ = std::fs::remove_file(log);
        result?;
        self.size()
    }
}

/// Returns the file, its size and the speed multiplier.
pub fn video(
    job: &Job,
    folder: &Path,
    progress: &mut dyn FnMut(f32),
) -> Result<(TempFile, u64, f64), Failure> {
    let info = probe::probe(job.tools, job.source, job.cancel)?;
    let timeline = probe::timeline(job.tools, job.source, &info, job.cancel)?;
    let (chain, alpha) = filters(&info, job.kind, job.fit);
    let mut video = Video {
        job,
        info,
        chain,
        alpha,
        temp: TempFile::in_folder(folder, job.kind.extension()),
        done: 0.0,
        progress,
    };
    let limit = job.kind.max_bytes();
    let natural = pace(timeline, limits::MAX_FPS);

    // Good quality first: simple clips are done after this.
    video.pass(natural, Rate::Quality(28), None, 0.5)?;
    let mut bytes = video.size()?;
    if bytes <= limit {
        return Ok((video.temp, bytes, natural.speed));
    }

    // Aim a little under the limit, then correct by what actually came out.
    let budget = |pace: Pace| (limit as f64 * 8.0 * 0.92 / pace.seconds()) as u64;
    let correct = |bits: u64, bytes: u64| {
        let ratio = limit as f64 * 0.92 / bytes as f64;
        ((bits as f64 * ratio.min(0.9)) as u64).max(1000)
    };
    let mut bits = budget(natural);
    for _ in 0..3 {
        bytes = video.two_pass(natural, bits)?;
        if bytes <= limit {
            return Ok((video.temp, bytes, natural.speed));
        }
        bits = correct(bits, bytes);
    }

    // Last resort: fewer frames. The dimensions never change.
    let mut previous = natural;
    for cap in [20.0, 15.0, 10.0, 6.0] {
        let slower = pace(timeline, cap);
        if slower.frames >= previous.frames {
            continue;
        }
        previous = slower;
        bytes = video.two_pass(slower, bits)?;
        if bytes <= limit {
            return Ok((video.temp, bytes, slower.speed));
        }
        bits = correct(bits, bytes);
    }
    Err(Failure::Message(format!(
        "Не удаётся уложиться в {} КБ даже при {:.0} кадр/с (получается {} КБ)",
        limit / 1024,
        previous.fps,
        bytes.div_ceil(1024)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(duration: f64, rate: Option<f64>) -> Pace {
        pace(Timeline { duration, rate }, 30.0)
    }

    #[test]
    fn pace_never_exceeds_three_seconds_or_thirty_fps() {
        let rates = [
            None,
            Some(0.2),
            Some(1.0),
            Some(1.6),
            Some(10.0),
            Some(24.0),
            Some(29.97),
            Some(60.0),
        ];
        for rate in rates {
            for tenth in 1..400 {
                let duration = f64::from(tenth) * 0.033;
                let p = at(duration, rate);
                assert!(p.fps <= 30.0 + 1e-9, "{duration} {rate:?} {p:?}");
                assert!(p.seconds() <= 3.0 + 1e-6, "{duration} {rate:?} {p:?}");
                assert_eq!(p.speed > 1.0, duration > TARGET_SECS + 0.0005);
            }
        }
    }

    #[test]
    fn short_clips_keep_speed_and_rate() {
        assert_eq!(
            at(2.0, Some(10.0)),
            Pace {
                speed: 1.0,
                fps: 10.0,
                frames: 20
            }
        );
        let long = at(10.0, Some(60.0));
        assert_eq!(long.frames, 89);
        assert!((long.speed - 10.0 / TARGET_SECS).abs() < 1e-9);
    }

    #[test]
    fn sizes() {
        assert_eq!(fit_inside(1920, 1080, 512, false), (512, 288));
        assert_eq!(fit_inside(1080, 1920, 512, true), (288, 512));
        assert_eq!(fit_inside(8, 4, 512, false), (512, 256));
        assert_eq!(fit_inside(5000, 1, 512, false), (512, 1));
        assert_eq!(fit_inside(5000, 1, 512, true), (512, 2));
    }
}
