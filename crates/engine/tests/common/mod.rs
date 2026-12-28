//! Test media, a batch runner and checks that do not rely on the engine.
//!
//! The engine runs on the ffmpeg that `Tools::locate` finds. Sources are made
//! with a full ffmpeg (Homebrew, or `STICKER_TEST_FFMPEG`): the embedded build
//! has no encoders for MP4 or GIF.

#![allow(dead_code)]

use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use sticker_core::{EmojiFit, Event, FileStatus, Mode, Settings, SourceFile, Tools};

pub fn tools() -> Tools {
    Tools::locate().expect("no ffmpeg")
}

pub fn generator() -> PathBuf {
    if let Some(path) = std::env::var_os("STICKER_TEST_FFMPEG") {
        return path.into();
    }
    ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .unwrap_or_else(|| "ffmpeg".into())
}

/// A temporary folder, removed at the end of the test.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "sticker-engine-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Every file name, hidden ones included.
    pub fn names(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path(folder))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the generator: `args`, then the output file.
pub fn make(args: &[&str], output: &Path) {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    // Encoded under a plain name: the image muxer would expand `%d`.
    let extension = output.extension().unwrap().to_string_lossy().into_owned();
    let plain = Dir::new();
    let temp = plain.path(&format!("made.{extension}"));
    let result = Command::new(generator())
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .arg(&temp)
        .output()
        .expect("cannot run the test ffmpeg");
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    std::fs::copy(&temp, output).unwrap();
}

/// One still picture from a lavfi description.
pub fn picture(lavfi: &str, output: &Path) {
    make(
        &["-f", "lavfi", "-i", lavfi, "-frames:v", "1", "-update", "1"],
        output,
    );
}

pub struct Outcome {
    /// The last status of every file.
    pub statuses: Vec<FileStatus>,
    pub events: Vec<Event>,
}

impl Outcome {
    pub fn done(&self, index: usize) -> (&Path, u64, f64) {
        match &self.statuses[index] {
            FileStatus::Done {
                output,
                bytes,
                speed,
            } => (output, *bytes, *speed),
            other => panic!("file {index} is not done: {other:?}"),
        }
    }
}

pub fn settings(mode: Mode, fit: EmojiFit, output_dir: PathBuf) -> Settings {
    Settings {
        mode,
        emoji_fit: fit,
        output_dir,
    }
}

/// Waits for `Finished` and checks the promises made about events.
pub fn collect(receiver: mpsc::Receiver<Event>, count: usize) -> Outcome {
    let mut events = Vec::new();
    loop {
        let event = receiver
            .recv_timeout(Duration::from_secs(120))
            .expect("no Finished event");
        let finished = matches!(event, Event::Finished);
        events.push(event);
        if finished {
            break;
        }
    }
    // Nothing may follow: the sender is dropped together with the batch.
    assert!(receiver.recv_timeout(Duration::from_secs(5)).is_err());

    let mut statuses: Vec<Option<FileStatus>> = vec![None; count];
    for event in &events {
        if let Event::File { index, status } = event {
            let previous = &statuses[*index];
            assert!(
                matches!(previous, None | Some(FileStatus::Running(_))),
                "status after the final one: {previous:?} then {status:?}"
            );
            if let (Some(FileStatus::Running(a)), FileStatus::Running(b)) = (previous, status) {
                assert!(b >= a, "progress went back from {a} to {b}");
                assert!((0.0..=1.0).contains(b));
            }
            statuses[*index] = Some(status.clone());
        }
    }
    let statuses = statuses
        .into_iter()
        .map(|s| {
            let status = s.expect("a file without a status");
            assert!(!matches!(
                status,
                FileStatus::Running(_) | FileStatus::Queued
            ));
            status
        })
        .collect();
    Outcome { statuses, events }
}

pub fn convert(files: &[SourceFile], mode: Mode, fit: EmojiFit, output_dir: &Path) -> Outcome {
    let (sender, receiver) = mpsc::channel();
    let _batch = sticker_engine::start(
        tools(),
        files.to_vec(),
        settings(mode, fit, output_dir.to_path_buf()),
        move |event| {
            let _ = sender.send(event);
        },
    );
    collect(receiver, files.len())
}

/// Scans one file and returns it; it must be accepted.
pub fn source(path: &Path) -> SourceFile {
    let mut scanned = sticker_engine::scan(&tools(), &[path.to_path_buf()]);
    assert_eq!(scanned.rejected, vec![], "{path:?}");
    assert_eq!(scanned.files.len(), 1, "{path:?}");
    scanned.files.remove(0)
}

/// Converts one file and returns the finished output.
pub fn one(path: &Path, mode: Mode, fit: EmojiFit, output_dir: &Path) -> (PathBuf, u64, f64) {
    let outcome = convert(&[source(path)], mode, fit, output_dir);
    let (output, bytes, speed) = outcome.done(0);
    assert_eq!(std::fs::metadata(output).unwrap().len(), bytes);
    (output.to_path_buf(), bytes, speed)
}

#[derive(Debug)]
pub struct Probe {
    pub width: u64,
    pub height: u64,
    pub codec: String,
    pub pix_fmt: String,
    pub alpha_mode: bool,
    pub streams: usize,
    pub frames: usize,
    /// As ffprobe reports for the whole file.
    pub duration: f64,
    pub fps: f64,
}

pub fn probe(path: &Path) -> Probe {
    let out = Command::new(tools().ffprobe)
        .args(["-v", "error", "-of", "json", "-count_packets"])
        .args(["-show_format", "-show_streams", "-i"])
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let streams = json["streams"].as_array().unwrap();
    let s = &streams[0];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let rate = text(&s["avg_frame_rate"]);
    let (a, b) = rate.split_once('/').unwrap_or(("0", "1"));
    Probe {
        width: s["width"].as_u64().unwrap(),
        height: s["height"].as_u64().unwrap(),
        codec: text(&s["codec_name"]),
        pix_fmt: text(&s["pix_fmt"]),
        alpha_mode: s["tags"]["alpha_mode"] == "1",
        streams: streams.len(),
        frames: text(&s["nb_read_packets"]).parse().unwrap(),
        duration: text(&json["format"]["duration"]).parse().unwrap_or(0.0),
        fps: a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap().max(1.0),
    }
}

/// All frames as RGBA.
pub struct Pixels {
    width: usize,
    frame: usize,
    data: Vec<u8>,
}

impl Pixels {
    pub fn count(&self) -> usize {
        self.data.len() / self.frame
    }

    pub fn at(&self, frame: usize, x: usize, y: usize) -> [u8; 4] {
        let start = frame * self.frame + (y * self.width + x) * 4;
        self.data[start..start + 4].try_into().unwrap()
    }
}

pub fn pixels(path: &Path) -> Pixels {
    let info = probe(path);
    let mut cmd = Command::new(tools().ffmpeg);
    cmd.args(["-v", "error", "-nostdin"]);
    if info.alpha_mode {
        cmd.args(["-c:v", "libvpx-vp9"]);
    }
    let out = cmd
        .arg("-i")
        .arg(OsStr::new(path))
        .args(["-fps_mode", "passthrough", "-pix_fmt", "rgba"])
        .args(["-c:v", "rawvideo", "-f", "rawvideo", "pipe:1"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let width = info.width as usize;
    Pixels {
        width,
        frame: width * info.height as usize * 4,
        data: out.stdout,
    }
}

#[track_caller]
pub fn assert_colour(actual: [u8; 4], expected: [u8; 4]) {
    if expected[3] == 0 {
        assert!(actual[3] < 12, "expected transparent, got {actual:?}");
        return;
    }
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() < 40),
        "expected {expected:?}, got {actual:?}"
    );
}
