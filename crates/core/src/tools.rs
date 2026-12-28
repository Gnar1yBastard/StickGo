use std::env::consts::EXE_SUFFIX;
use std::path::{Path, PathBuf};

/// Paths of the ffmpeg binaries.
#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// Order: `STICKER_FFMPEG_DIR`, then next to our executable (the installed
    /// app). Debug builds also try `vendor/ffmpeg/bin` and Homebrew.
    pub fn locate() -> Result<Self, String> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(dir) = std::env::var_os("STICKER_FFMPEG_DIR") {
            dirs.push(dir.into());
        }
        if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
            dirs.push(dir.to_path_buf());
        }
        // Kept out of release builds: it would embed the path of the build machine.
        #[cfg(debug_assertions)]
        dirs.extend([
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/bin"),
            "/opt/homebrew/bin".into(),
        ]);
        dirs.iter()
            .map(|d| Self {
                ffmpeg: d.join(format!("ffmpeg{EXE_SUFFIX}")),
                ffprobe: d.join(format!("ffprobe{EXE_SUFFIX}")),
            })
            .find(|t| t.ffmpeg.is_file() && t.ffprobe.is_file())
            .ok_or_else(|| "Не найден встроенный ffmpeg. Переустанови программу.".to_string())
    }
}
