//! Picks output names that overwrite nothing.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Room left in a 255 byte file name for a number and an extension.
const STEM_BYTES: usize = 200;

fn stem_of(source: &Path) -> String {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // A leading dot would hide the result.
    let stem = stem.trim_start_matches('.');
    let stem = if cfg!(windows) {
        windows_stem(stem)
    } else {
        stem.into()
    };
    let mut end = stem.len().min(STEM_BYTES);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 {
        "sticker".into()
    } else {
        stem[..end].into()
    }
}

/// Windows reads `CON`, `nul.tar` or `COM1 ` as a device, not as a file, even
/// with an extension added.
fn windows_stem(stem: &str) -> String {
    let first = stem.split('.').next().unwrap_or_default();
    let first = first.trim_end_matches(' ').to_ascii_uppercase();
    let numbered = first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        });
    let device = matches!(
        first.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    );
    if device || numbered {
        format!("_{stem}")
    } else {
        stem.into()
    }
}

/// Removes a file of ours. On Windows an antivirus or the indexer may have a
/// new file open for a moment, so it is tried again.
pub fn remove_temp(path: &Path) {
    let attempts = if cfg!(windows) { 20 } else { 1 };
    for _ in 0..attempts {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => break,
        }
    }
}

/// Names promised to the files of one batch.
pub struct Names {
    folder: PathBuf,
    /// Lower case: the macOS and Windows file systems usually ignore case.
    taken: Mutex<HashSet<String>>,
}

impl Names {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            taken: Mutex::default(),
        }
    }

    /// `name.ext`, `name (2).ext`, … whichever is free on disk and not promised.
    pub fn reserve(&self, source: &Path, extension: &str) -> PathBuf {
        let stem = stem_of(source);
        let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let mut number = 1u32;
        loop {
            let name = match number {
                1 => format!("{stem}.{extension}"),
                n => format!("{stem} ({n}).{extension}"),
            };
            let path = self.folder.join(&name);
            // `symlink_metadata` also sees dangling links.
            if path.symlink_metadata().is_err() && taken.insert(name.to_lowercase()) {
                return path;
            }
            number += 1;
        }
    }

    /// Moves the finished file to `wanted`, or to another free name if something
    /// appeared there meanwhile. Never replaces a file.
    pub fn publish(
        &self,
        temp: &Path,
        mut wanted: PathBuf,
        source: &Path,
        extension: &str,
    ) -> io::Result<PathBuf> {
        for _ in 0..1000 {
            // A hard link fails if the name exists, unlike a rename.
            match std::fs::hard_link(temp, &wanted) {
                Ok(()) => {
                    remove_temp(temp);
                    return Ok(wanted);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                // Some disks (exFAT) have no hard links.
                Err(_) if wanted.symlink_metadata().is_err() => {
                    std::fs::rename(temp, &wanted)?;
                    return Ok(wanted);
                }
                Err(_) => {}
            }
            wanted = self.reserve(source, extension);
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_get_an_underscore() {
        for name in ["CON", "con", "Nul.tar", "COM1", "lpt9 ", "AUX.x.y", "COM¹", "conout$"] {
            assert_eq!(windows_stem(name), format!("_{name}"));
        }
        for name in ["CONSOLE", "COM", "COM10", "кот", "a.con", "nul_"] {
            assert_eq!(windows_stem(name), name);
        }
    }
}
