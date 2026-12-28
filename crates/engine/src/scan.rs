//! Finds media in the dropped files and folders and probes it.

use crate::probe::{self, ProbeError};
use crate::ScanResult;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use sticker_core::{SourceFile, Tools};

/// Left in folders created for the results, so that they are not converted again.
pub const OUTPUT_MARKER: &str = ".sticker-output";

const EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jfif", "webp", "gif", "bmp", "tif", "tiff", "avif", "heic",
    "heif", "mp4", "m4v", "mov", "webm", "mkv", "avi", "flv", "wmv", "mpg", "mpeg", "3gp", "ts",
    "m2ts", "mts", "ogv",
];

fn is_media(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let known = EXTENSIONS.iter().any(|k| k.eq_ignore_ascii_case(extension));
    // `.ts` and `.mts` are far more often TypeScript than MPEG transport streams.
    let code = ["ts", "mts"]
        .iter()
        .any(|k| k.eq_ignore_ascii_case(extension));
    known && (!code || is_transport_stream(path))
}

/// MPEG-TS packets start with 0x47; M2TS puts four bytes in front of each.
fn is_transport_stream(path: &Path) -> bool {
    let mut head = [0u8; 197];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && ((head[0] == 0x47 && head[188] == 0x47) || (head[4] == 0x47 && head[196] == 0x47))
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        || has_hidden_attribute(path)
}

/// Windows marks hidden files with an attribute, not with a dot.
#[cfg(windows)]
fn has_hidden_attribute(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & HIDDEN != 0)
}

#[cfg(not(windows))]
fn has_hidden_attribute(_path: &Path) -> bool {
    false
}

/// Writes the empty marker file, hidden on Windows too.
pub fn write_marker(folder: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const HIDDEN: u32 = 0x2;
        options.attributes(HIDDEN);
    }
    options.open(folder.join(OUTPUT_MARKER)).map(drop)
}

/// What a file or folder is, however it was reached.
#[derive(PartialEq, Eq, Hash)]
enum Identity {
    /// (device, inode); on Windows (volume, file index).
    Node(u64, u64),
    /// For the Windows file systems that give no index.
    #[cfg(windows)]
    Path(PathBuf),
}

#[cfg(unix)]
fn identity(_path: &Path, meta: &std::fs::Metadata) -> Identity {
    use std::os::unix::fs::MetadataExt;
    Identity::Node(meta.dev(), meta.ino())
}

#[cfg(windows)]
fn identity(path: &Path, _meta: &std::fs::Metadata) -> Identity {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    };

    // No access rights asked: enough for the identity, also of a folder that
    // cannot be listed. Links and junctions are followed.
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path);
    if let Ok(file) = file {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open and `info` is a valid place for the answer.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
        let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
        if ok != 0 && index != 0 {
            return Identity::Node(u64::from(info.dwVolumeSerialNumber), index);
        }
    }
    Identity::Path(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// "img2" before "img10", letters compared without case.
fn natural(a: &Path, b: &Path) -> Ordering {
    fn key(path: &Path) -> Vec<char> {
        path.to_string_lossy()
            .chars()
            .flat_map(char::to_lowercase)
            .map(|c| if c == 'ё' { 'е' } else { c })
            .collect()
    }
    fn number(chars: &[char], at: &mut usize) -> Vec<char> {
        while chars.get(*at) == Some(&'0') {
            *at += 1;
        }
        let start = *at;
        while chars.get(*at).is_some_and(char::is_ascii_digit) {
            *at += 1;
        }
        chars[start..*at].to_vec()
    }
    let (x, y) = (key(a), key(b));
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        let order = if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let (m, n) = (number(&x, &mut i), number(&y, &mut j));
            m.len().cmp(&n.len()).then_with(|| m.cmp(&n))
        } else {
            let order = x[i].cmp(&y[j]);
            i += 1;
            j += 1;
            order
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

#[derive(Default)]
struct Walk {
    files: Vec<PathBuf>,
    rejected: Vec<(PathBuf, String)>,
    /// Folders and files already taken: no symlink loops, nothing converted
    /// twice.
    seen: HashSet<Identity>,
}

impl Walk {
    fn file(&mut self, path: PathBuf, meta: &std::fs::Metadata) {
        if is_media(&path) && self.seen.insert(identity(&path, meta)) {
            self.files.push(path);
        }
    }

    fn folder(&mut self, root: PathBuf, meta: &std::fs::Metadata) {
        if !self.seen.insert(identity(&root, meta)) {
            return;
        }
        // An explicit stack: a deep tree must not overflow the thread stack.
        let mut stack = vec![(root, true)];
        while let Some((path, is_folder)) = stack.pop() {
            if !is_folder {
                self.files.push(path);
                continue;
            }
            let entries = match std::fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(_) => {
                    self.rejected.push((path, "Нет доступа к папке".into()));
                    continue;
                }
            };
            let mut children: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|child| !is_hidden(child))
                .collect();
            children.sort_by(|a, b| natural(a, b));
            let mut found = Vec::new();
            for child in children {
                // Follows links; a broken link is silently skipped.
                let Ok(meta) = std::fs::metadata(&child) else {
                    continue;
                };
                let id = identity(&child, &meta);
                if meta.is_dir() {
                    if !child.join(OUTPUT_MARKER).exists() && self.seen.insert(id) {
                        found.push((child, true));
                    }
                } else if meta.is_file() && is_media(&child) && self.seen.insert(id) {
                    found.push((child, false));
                }
            }
            stack.extend(found.into_iter().rev());
        }
    }
}

pub fn scan(tools: &Tools, inputs: &[PathBuf]) -> ScanResult {
    let mut inputs: Vec<&PathBuf> = inputs.iter().collect();
    inputs.sort_by(|a, b| natural(a, b));

    let mut walk = Walk::default();
    for input in inputs {
        match std::fs::metadata(input) {
            Ok(meta) if meta.is_dir() => walk.folder(input.clone(), &meta),
            Ok(meta) if meta.is_file() => walk.file(input.clone(), &meta),
            Ok(_) => {}
            Err(_) => walk
                .rejected
                .push((input.clone(), "Файл не найден или нет доступа".into())),
        }
    }

    let paths = walk.files;
    let results: Vec<Mutex<Option<Result<SourceFile, String>>>> =
        paths.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let never = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(paths.len()) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Relaxed);
                let Some(path) = paths.get(index) else {
                    break;
                };
                let result = match probe::probe(tools, path, &never) {
                    Ok(info) => {
                        let (width, height) = info.display_size();
                        Ok(SourceFile {
                            path: path.clone(),
                            media: info.media,
                            width,
                            height,
                            duration_secs: info.duration,
                        })
                    }
                    Err(ProbeError::Bad(reason)) => Err(reason),
                    Err(ProbeError::Cancelled) => break,
                };
                if let Ok(mut slot) = results[index].lock() {
                    *slot = Some(result);
                }
            });
        }
    });

    let mut scanned = ScanResult {
        files: Vec::new(),
        rejected: walk.rejected,
    };
    for (path, slot) in paths.into_iter().zip(results) {
        match slot.into_inner().ok().flatten() {
            Some(Ok(file)) => scanned.files.push(file),
            Some(Err(reason)) => scanned.rejected.push((path, reason)),
            None => scanned
                .rejected
                .push((path, "Не удалось прочитать файл".into())),
        }
    }
    scanned
}
