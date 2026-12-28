//! Shared contract between the engine, the verifier and the GUI.

use std::path::PathBuf;

pub mod process;
mod tools;
pub use tools::Tools;

/// Telegram limits, from https://core.telegram.org/stickers
pub mod limits {
    pub const STICKER_SIDE: u32 = 512;
    pub const EMOJI_SIDE: u32 = 100;
    pub const MAX_VIDEO_SECS: f64 = 3.0;
    pub const MAX_FPS: f64 = 30.0;
    pub const MAX_VIDEO_BYTES: u64 = 256 * 1024;
    /// The page says 256 KB for video emoji too, but Telegram refuses them as
    /// too large from about 64 KB. A little less, so 64 000 bytes also fits.
    pub const MAX_VIDEO_EMOJI_BYTES: u64 = 62 * 1024;
    /// Not stated on the page; a conservative limit of our own.
    pub const MAX_STATIC_BYTES: u64 = 512 * 1024;
}

/// What the user picks in the GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    VideoSticker,
    StaticSticker,
    /// Images become static emoji, videos and animations become video emoji.
    Emoji,
}

/// What one output file must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    StaticSticker,
    VideoSticker,
    StaticEmoji,
    VideoEmoji,
}

impl OutputKind {
    pub fn is_video(self) -> bool {
        matches!(self, Self::VideoSticker | Self::VideoEmoji)
    }
    pub fn is_emoji(self) -> bool {
        matches!(self, Self::StaticEmoji | Self::VideoEmoji)
    }
    pub fn extension(self) -> &'static str {
        if self.is_video() { "webm" } else { "png" }
    }
    pub fn max_bytes(self) -> u64 {
        match self {
            Self::VideoSticker => limits::MAX_VIDEO_BYTES,
            Self::VideoEmoji => limits::MAX_VIDEO_EMOJI_BYTES,
            Self::StaticSticker | Self::StaticEmoji => limits::MAX_STATIC_BYTES,
        }
    }
}

/// `Animated` covers videos plus GIF/APNG/WEBP that have more than one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Animated,
}

impl Mode {
    /// `None` means the file does not fit this mode and must be skipped.
    pub fn output_for(self, media: MediaKind) -> Option<OutputKind> {
        match (self, media) {
            (Mode::VideoSticker, MediaKind::Animated) => Some(OutputKind::VideoSticker),
            (Mode::VideoSticker, MediaKind::Image) => None,
            (Mode::StaticSticker, _) => Some(OutputKind::StaticSticker),
            (Mode::Emoji, MediaKind::Image) => Some(OutputKind::StaticEmoji),
            (Mode::Emoji, MediaKind::Animated) => Some(OutputKind::VideoEmoji),
        }
    }
}

/// How a non-square source is fitted into a 100x100 emoji.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiFit {
    /// Whole picture, transparent margins.
    #[default]
    Pad,
    /// Fill the square, cut the edges around the center.
    Crop,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub mode: Mode,
    pub emoji_fit: EmojiFit,
    pub output_dir: PathBuf,
}

/// Result of scanning the dropped files and folders.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    pub path: PathBuf,
    pub media: MediaKind,
    pub width: u32,
    pub height: u32,
    /// `None` for still images.
    pub duration_secs: Option<f64>,
}

impl SourceFile {
    /// Speed multiplier needed to fit the limit; 1.0 means unchanged.
    pub fn speed_factor(&self) -> f64 {
        self.duration_secs
            .map_or(1.0, |d| (d / limits::MAX_VIDEO_SECS).max(1.0))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FileStatus {
    Queued,
    /// 0.0..=1.0
    Running(f32),
    Done { output: PathBuf, bytes: u64, speed: f64 },
    /// Text is Russian and shown to the user as is.
    Skipped(String),
    Failed(String),
    Cancelled,
}

/// `index` is the position in the `Vec<SourceFile>` given to the engine.
#[derive(Debug, Clone)]
pub enum Event {
    File { index: usize, status: FileStatus },
    /// Sent exactly once, last, also after a cancel.
    Finished,
}
