//! Hidden flags for looking at the window without real files.
//!
//! `--demo[=ready|running|done|emoji|drag|empty]`, `--demo-rows=N`, `--theme=light|dark`.
//!
//! Debug builds also drive a real conversion without a mouse: `--add=PATH` (repeatable),
//! `--run` to start once the files are read, `--screenshot=FILE.bmp` to save the window
//! and quit, `--close-after-ms=N` to close the window as the user would.

use std::path::PathBuf;

use eframe::egui;
use sticker_core::{Event, FileStatus, MediaKind, Mode, SourceFile};
use sticker_engine::ScanResult;

use crate::state::{Model, Root};

#[derive(Default)]
pub struct Flags {
    pub demo: Option<String>,
    rows: Option<usize>,
    theme: Option<egui::Theme>,
    screenshot: Option<PathBuf>,
    pub add: Vec<PathBuf>,
    pub run: bool,
    close_after_ms: Option<u64>,
    #[cfg(debug_assertions)]
    opened: Option<std::time::Instant>,
    #[cfg(debug_assertions)]
    frames: u32,
}

impl Flags {
    pub fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut flags = Self::default();
        for arg in args {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (arg.as_str(), None),
            };
            match (name, value) {
                ("--demo", value) => flags.demo = Some(value.unwrap_or("running").to_string()),
                ("--demo-rows", Some(n)) => flags.rows = n.parse().ok(),
                ("--theme", Some("light")) => flags.theme = Some(egui::Theme::Light),
                ("--theme", Some("dark")) => flags.theme = Some(egui::Theme::Dark),
                ("--screenshot", Some(path)) => flags.screenshot = Some(path.into()),
                ("--add", Some(path)) if cfg!(debug_assertions) => flags.add.push(path.into()),
                ("--run", None) if cfg!(debug_assertions) => flags.run = true,
                ("--close-after-ms", Some(n)) => flags.close_after_ms = n.parse().ok(),
                _ => {}
            }
        }
        flags
    }

    pub fn shows_drag(&self) -> bool {
        self.demo.as_deref() == Some("drag")
    }

    pub fn apply(&self, ctx: &egui::Context, model: &mut Model) {
        if let Some(theme) = self.theme {
            ctx.set_theme(theme);
        }
        match self.demo.as_deref() {
            None | Some("empty") => {}
            Some(kind) => fill(model, kind, self.rows.unwrap_or(0)),
        }
    }

    #[cfg(debug_assertions)]
    pub fn close_when_due(&mut self, ctx: &egui::Context) {
        let Some(ms) = self.close_after_ms else {
            return;
        };
        let delay = std::time::Duration::from_millis(ms);
        let elapsed = self.opened.get_or_insert_with(std::time::Instant::now).elapsed();
        if elapsed < delay {
            ctx.request_repaint_after(delay - elapsed);
        } else {
            self.close_after_ms = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    #[cfg(debug_assertions)]
    pub fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.screenshot else {
            return;
        };
        self.frames += 1;
        // Let the fonts, the layout and the output folder settle first.
        if self.frames < 20 {
            ctx.request_repaint();
        } else if self.frames == 20 {
            let (path, ctx_after) = (path.clone(), ctx.clone());
            ctx.request_screenshot(move |image| {
                if let Err(error) = std::fs::write(&path, bmp(&image)) {
                    eprintln!("screenshot: {error}");
                }
                ctx_after.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
    }
}

/// 32-bit top-down BMP, which needs no image library.
#[cfg(debug_assertions)]
fn bmp(image: &egui::ColorImage) -> Vec<u8> {
    let [width, height] = image.resolution();
    let data = width * height * 4;
    let mut out = Vec::with_capacity(54 + data);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + data) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for pixel in image.pixels() {
        out.extend_from_slice(&[pixel.b(), pixel.g(), pixel.r(), 255]);
    }
    out
}

fn fill(model: &mut Model, kind: &str, extra_rows: usize) {
    let pictures = PathBuf::from(if cfg!(windows) {
        r"C:\Users\demo\Pictures"
    } else {
        "/Users/demo/Pictures"
    });
    let root = pictures.join("котики");
    let media = |name: &str, width, height, seconds: Option<f64>| SourceFile {
        path: root.join(name),
        media: if seconds.is_some() {
            MediaKind::Animated
        } else {
            MediaKind::Image
        },
        width,
        height,
        duration_secs: seconds,
    };
    let mut files = vec![
        media("01 прыжок.mp4", 1920, 1080, Some(2.4)),
        media("02 умывается.gif", 480, 480, Some(12.6)),
        media("03 очень длинное название файла, которое не помещается в строку целиком.mov", 3840, 2160, Some(47.0)),
        media("04 спит.png", 2048, 1536, None),
        media("05 зевок.webm", 640, 640, Some(3.4)),
        media("06 лапа.mp4", 1280, 720, Some(6.0)),
        media("08 взгляд.jpg", 900, 1200, None),
        media("09 хвост.mp4", 1080, 1920, Some(1.5)),
    ];
    files.extend((0..extra_rows).map(|i| {
        let seconds = (i % 3 != 0).then_some(1.0 + (i % 40) as f64 / 2.0);
        media(&format!("кадр {i:05}.mp4"), 1280, 720, seconds)
    }));
    let result = ScanResult {
        files,
        rejected: vec![(root.join("07 битый.mp4"), "файл повреждён или это не видео".into())],
    };

    if kind == "emoji" {
        model.set_mode(Mode::Emoji);
    }
    let inputs = vec![root.clone()];
    let Some(job) = model.add_inputs(inputs) else {
        return;
    };
    model.scan_done(job.generation, vec![Root { path: root, is_dir: true }], result);
    if kind != "running" && kind != "done" {
        return;
    }

    let out = pictures.join("котики_стикеры");
    let Some(prepare) = model.begin() else {
        return;
    };
    let Some(start) = model.prepared(prepare.generation, Ok(out.clone())) else {
        return;
    };
    for (index, file) in start.files.iter().enumerate() {
        let finished = FileStatus::Done {
            output: out.join(format!("{index}.webm")),
            bytes: 180_000 + (index as u64 % 60) * 1000,
            speed: file.speed_factor(),
        };
        let status = match (kind, index) {
            (_, 3) => FileStatus::Failed("не удалось уложиться в 256 КБ".into()),
            ("done", _) | (_, 0 | 1) => finished,
            (_, 2) => FileStatus::Running(0.42),
            _ => continue,
        };
        model.apply(start.generation, Event::File { index, status });
    }
    if kind == "done" {
        model.apply(start.generation, Event::Finished);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Phase;

    fn demo(kind: &str) -> Model {
        let mut model = Model::default();
        fill(&mut model, kind, 0);
        model
    }

    #[test]
    fn demo_states_match_their_names() {
        assert_eq!(demo("ready").phase(), Phase::Idle);
        assert_eq!(demo("running").phase(), Phase::Running);
        assert!(demo("done").summary().is_some());
        assert_eq!(demo("emoji").mode(), Mode::Emoji);
    }

    #[test]
    fn flags_are_read() {
        let flags = Flags::parse(["--demo=drag", "--theme=dark", "--demo-rows=5"].map(String::from).into_iter());
        assert!(flags.shows_drag());
        assert_eq!(flags.theme, Some(egui::Theme::Dark));
        assert_eq!(flags.rows, Some(5));
    }
}
