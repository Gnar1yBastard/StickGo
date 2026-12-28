//! `convert <sticker|video-sticker|emoji> <output folder> <files or folders...>`
//!
//! The engine without the window, to check an installed copy:
//! `STICKER_FFMPEG_DIR` points at the folder with its ffmpeg.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;

use sticker_core::{Event, FileStatus, Mode, Settings, Tools};

const USAGE: &str = "usage: convert <sticker|video-sticker|emoji> <output folder> <inputs...>";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let mode = match args.next().as_ref().and_then(|a| a.to_str()) {
        Some("sticker") => Mode::StaticSticker,
        Some("video-sticker") => Mode::VideoSticker,
        Some("emoji") => Mode::Emoji,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let Some(output_dir) = args.next().map(PathBuf::from) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let inputs: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let tools = match Tools::locate() {
        Ok(tools) => tools,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };

    let scanned = sticker_engine::scan(&tools, &inputs);
    let mut failed = !scanned.rejected.is_empty() || scanned.files.is_empty();
    for (path, reason) in &scanned.rejected {
        println!("REJECTED  {}: {reason}", path.display());
    }

    let (sender, receiver) = mpsc::channel();
    let settings = Settings {
        mode,
        emoji_fit: Default::default(),
        output_dir,
    };
    let _batch = sticker_engine::start(tools, scanned.files.clone(), settings, move |event| {
        let _ = sender.send(event);
    });
    for event in receiver {
        let (index, status) = match event {
            Event::File { index, status } => (index, status),
            Event::Finished => break,
        };
        let source = scanned.files[index].path.display();
        match status {
            FileStatus::Done { output, bytes, .. } => {
                println!("DONE      {source} -> {} ({bytes} bytes)", output.display());
            }
            FileStatus::Skipped(reason) => println!("SKIPPED   {source}: {reason}"),
            FileStatus::Failed(reason) => {
                failed = true;
                println!("FAILED    {source}: {reason}");
            }
            FileStatus::Queued | FileStatus::Running(_) | FileStatus::Cancelled => {}
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
