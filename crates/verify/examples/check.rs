//! `check <sticker|video-sticker|emoji|video-emoji> <files...>`

use std::path::Path;
use std::process::ExitCode;

use sticker_core::{OutputKind, Tools};

const USAGE: &str = "Использование: check <sticker|video-sticker|emoji|video-emoji> <файлы...>";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let kind = match args.next().as_ref().and_then(|a| a.to_str()) {
        Some("sticker") => OutputKind::StaticSticker,
        Some("video-sticker") => OutputKind::VideoSticker,
        Some("emoji") => OutputKind::StaticEmoji,
        Some("video-emoji") => OutputKind::VideoEmoji,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let files: Vec<_> = args.collect();
    if files.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let tools = match Tools::locate() {
        Ok(tools) => tools,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };

    let mut failed = false;
    for file in &files {
        let path = Path::new(file);
        match sticker_verify::verify(&tools, path, kind) {
            Ok(()) => println!("OK    {}", path.display()),
            Err(errors) => {
                failed = true;
                println!("FAIL  {}", path.display());
                for error in errors {
                    println!("      {error}");
                }
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
