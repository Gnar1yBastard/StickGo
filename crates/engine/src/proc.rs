//! Runs ffmpeg/ffprobe: drains both pipes, can be cancelled at any moment.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often the cancel flag is looked at.
const TICK: Duration = Duration::from_millis(20);
/// How long to wait for leftover output after the process has exited.
const GRACE: Duration = Duration::from_millis(500);
/// Only the tail of stderr is kept, the reason of a failure is at the end.
const STDERR_TAIL: usize = 16 * 1024;

#[derive(Debug)]
pub enum RunError {
    Cancelled,
    /// The process failed; holds the tail of its stderr.
    Failed(String),
    /// The program could not be started at all.
    Spawn,
}

enum Chunk {
    Out(Vec<u8>),
    Err(Vec<u8>),
}

/// Kills the child if we leave early, including by a panic in a callback.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn pump(mut pipe: impl Read + Send + 'static, tx: Sender<Chunk>, wrap: fn(Vec<u8>) -> Chunk) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx.send(wrap(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
}

/// Returns everything written to stdout. With `on_line`, stdout is handed over
/// line by line instead and the returned buffer is empty.
pub fn run(
    mut cmd: Command,
    cancel: &AtomicBool,
    mut on_line: Option<&mut dyn FnMut(&str)>,
) -> Result<Vec<u8>, RunError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(RunError::Cancelled);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // macOS has no atomic close-on-exec pipes: two spawns at once could hand
    // one child the other's pipe and delay its end-of-file.
    static SPAWN: Mutex<()> = Mutex::new(());
    let mut child = {
        let _lock = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        Guard(cmd.spawn().map_err(|_| RunError::Spawn)?)
    };
    sticker_core::process::adopt(&child.0);

    let (tx, rx) = mpsc::channel();
    if let Some(pipe) = child.0.stdout.take() {
        pump(pipe, tx.clone(), Chunk::Out);
    }
    if let Some(pipe) = child.0.stderr.take() {
        pump(pipe, tx, Chunk::Err);
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exited: Option<Instant> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        match rx.recv_timeout(TICK) {
            Ok(Chunk::Out(data)) => {
                stdout.extend_from_slice(&data);
                if let Some(callback) = on_line.as_mut() {
                    while let Some(end) = stdout.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = stdout.drain(..=end).collect();
                        callback(String::from_utf8_lossy(&line).trim());
                    }
                }
                exited = exited.map(|_| Instant::now());
            }
            Ok(Chunk::Err(data)) => {
                stderr.extend_from_slice(&data);
                if stderr.len() > STDERR_TAIL * 2 {
                    stderr.drain(..stderr.len() - STDERR_TAIL);
                }
                exited = exited.map(|_| Instant::now());
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        match exited {
            Some(since) if since.elapsed() > GRACE => break,
            Some(_) => {}
            None => {
                if matches!(child.0.try_wait(), Ok(Some(_))) {
                    exited = Some(Instant::now());
                }
            }
        }
    }

    // Both pipes are closed; the process may still need a moment to exit.
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RunError::Cancelled);
        }
        match child.0.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(TICK),
            Err(_) => return Err(RunError::Spawn),
        }
    };
    if !status.success() {
        return Err(RunError::Failed(
            String::from_utf8_lossy(&stderr).into_owned(),
        ));
    }
    if on_line.is_some() {
        stdout.clear();
    }
    Ok(stdout)
}

/// A short Russian explanation of a failed run.
pub fn explain(error: &RunError) -> String {
    let stderr = match error {
        RunError::Cancelled => return "Отменено".into(),
        RunError::Spawn => return "Не удалось запустить встроенный ffmpeg".into(),
        RunError::Failed(stderr) => stderr,
    };
    let has = |needle: &str| stderr.contains(needle);
    let message = if has("hardware accelerated AV1") {
        if cfg!(windows) {
            "Не удалось прочитать AV1: эта видеокарта его не поддерживает"
        } else {
            "AV1 читается только на Mac с чипом M3 и новее"
        }
    } else if has("No space left") {
        "Не хватает места на диске"
    } else if has("Permission denied") || has("Operation not permitted") {
        "Нет доступа к файлу или папке"
    } else if has("No such file or directory") {
        "Файл не найден"
    } else if has("Read-only file system") {
        "Папка доступна только для чтения"
    } else if has("Unknown encoder") || has("Encoder not found") || has("No such filter") {
        "Встроенный ffmpeg собран без нужного модуля. Переустанови программу"
    } else if has("Decoder") && has("not found") {
        "Этот кодек не поддерживается"
    } else if has("Invalid data") || has("moov atom not found") || has("Error while decoding") {
        "Файл повреждён или формат не поддерживается"
    } else if has("Cannot allocate memory") {
        "Не хватило памяти"
    } else {
        "ffmpeg не смог обработать файл"
    };
    message.into()
}
