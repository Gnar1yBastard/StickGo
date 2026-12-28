//! Downloading with the system's own `curl`, which macOS and Windows 10 1803+
//! carry: its TLS and certificates are kept up to date by the system, and the
//! app gets no network code of its own.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Why a download did not happen.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    /// For the user, in Russian.
    Failed(String),
}

impl From<&str> for Error {
    fn from(text: &str) -> Self {
        Self::Failed(text.into())
    }
}

impl From<String> for Error {
    fn from(text: String) -> Self {
        Self::Failed(text)
    }
}

pub struct Client {
    /// Plain http too: only for a local test server, only in debug builds.
    pub plain_http: bool,
}

impl Client {
    /// Hands the body to `sink` piece by piece and stops at `limit` bytes.
    fn stream(
        &self,
        url: &str,
        limit: u64,
        seconds: u32,
        cancel: &AtomicBool,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let protocols = if self.plain_http {
            "=http,https"
        } else {
            "=https"
        };
        let mut command = sticker_core::process::command(&curl());
        command
            // `-q` must come first: no settings from a ~/.curlrc.
            .args(["-q", "--silent", "--show-error", "--fail", "--location"])
            .args(["--max-redirs", "5", "--connect-timeout", "20"])
            .args(["--speed-limit", "1024", "--speed-time", "30"])
            .args(["--proto", protocols, "--proto-redir", protocols])
            .args(["--max-time", &seconds.to_string()])
            .args(["--max-filesize", &limit.to_string()])
            .args([
                "--user-agent",
                concat!("StickGo/", env!("CARGO_PKG_VERSION")),
            ])
            .args(["--output", "-", "--", url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| format!("не запустился curl: {error}"))?;
        sticker_core::process::adopt(&child);
        let mut stdout = child.stdout.take().expect("stdout is piped");

        // The pipe is read on its own thread, so a stalled server cannot keep
        // "Cancel" waiting.
        let (sender, chunks) = sync_channel::<Vec<u8>>(4);
        let reader = thread::spawn(move || {
            let mut buffer = vec![0; 64 * 1024];
            while let Ok(read @ 1..) = stdout.read(&mut buffer) {
                if sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });

        let mut total = 0u64;
        let outcome = loop {
            if cancel.load(Ordering::Relaxed) {
                break Err(Error::Cancelled);
            }
            match chunks.recv_timeout(Duration::from_millis(100)) {
                Ok(chunk) => {
                    total += chunk.len() as u64;
                    if total > limit {
                        break Err("файл обновления слишком большой".into());
                    }
                    if let Err(error) = sink(&chunk) {
                        break Err(error);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Ok(()),
            }
        };
        if outcome.is_err() {
            let _ = child.kill();
        }
        drop(chunks);
        let _ = reader.join();
        let output = child
            .wait_with_output()
            .map_err(|error| format!("curl: {error}"))?;
        outcome?;
        if !output.status.success() {
            let code = output.status.code().unwrap_or(-1);
            let details = String::from_utf8_lossy(&output.stderr);
            return Err(Error::Failed(explain(code, details.trim())));
        }
        Ok(total)
    }

    /// A small file into memory.
    pub fn bytes(&self, url: &str, limit: u64, cancel: &AtomicBool) -> Result<Vec<u8>, Error> {
        let mut body = Vec::new();
        self.stream(url, limit, 60, cancel, &mut |chunk| {
            body.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(body)
    }

    /// Writes `url` into `target`, which must be exactly `size` bytes with this
    /// checksum. Nothing is left behind otherwise.
    #[allow(clippy::too_many_arguments)]
    pub fn file(
        &self,
        url: &str,
        target: &Path,
        size: u64,
        sha256: &[u8; 32],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Error> {
        let write_error =
            |error: std::io::Error| Error::Failed(format!("не записался файл: {error}"));
        let mut file = File::create(target).map_err(write_error)?;
        let mut hash = Sha256::new();
        let mut got = 0;
        let outcome = self
            .stream(url, size, 3600, cancel, &mut |chunk| {
                file.write_all(chunk).map_err(write_error)?;
                hash.update(chunk);
                got += chunk.len() as u64;
                progress(got);
                Ok(())
            })
            .and_then(|total| {
                file.flush().map_err(write_error)?;
                if total != size || hash.finalize().as_slice() != sha256 {
                    return Err("скачанный файл повреждён, попробуйте ещё раз".into());
                }
                Ok(())
            });
        if outcome.is_err() {
            drop(file);
            let _ = std::fs::remove_file(target);
        }
        outcome
    }
}

fn explain(code: i32, details: &str) -> String {
    let text = match code {
        6 | 7 => "нет связи с GitHub",
        22 => "GitHub не отдал файл обновления",
        28 => "сервер не отвечает",
        35 | 60 => "не удалось установить защищённое соединение",
        63 => "файл обновления слишком большой",
        _ => "не удалось скачать",
    };
    if details.is_empty() {
        format!("{text} (curl {code})")
    } else {
        format!("{text} ({details})")
    }
}

fn curl() -> PathBuf {
    if cfg!(windows) {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Path::new(&windows).join("System32").join("curl.exe")
    } else {
        PathBuf::from("/usr/bin/curl")
    }
}
