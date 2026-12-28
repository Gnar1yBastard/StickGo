//! Scans sources and converts them with ffmpeg on background threads.

mod convert;
mod naming;
mod probe;
mod proc;
mod scan;

use convert::{Failure, Job};
use naming::Names;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use sticker_core::{Event, FileStatus, OutputKind, Settings, SourceFile, Tools};

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub files: Vec<SourceFile>,
    /// Unreadable media: path and a Russian reason. Non-media files are ignored.
    pub rejected: Vec<(PathBuf, String)>,
}

/// Blocking: call it off the UI thread. Folders are walked recursively.
pub fn scan(tools: &Tools, inputs: &[PathBuf]) -> ScanResult {
    scan::scan(tools, inputs)
}

/// Running batch. Dropping it does not cancel the work.
pub struct Batch {
    cancel: Arc<AtomicBool>,
}

impl Batch {
    /// Returns at once; running ffmpeg processes are killed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Returns at once. `on_event` is called from worker threads.
pub fn start(
    tools: Tools,
    files: Vec<SourceFile>,
    settings: Settings,
    on_event: impl Fn(Event) + Send + Sync + 'static,
) -> Batch {
    let cancel = Arc::new(AtomicBool::new(false));
    let run = Arc::new(Run {
        tools,
        reported: files.iter().map(|_| AtomicBool::new(false)).collect(),
        files,
        names: Names::new(settings.output_dir.clone()),
        settings,
        cancel: cancel.clone(),
        on_event: Box::new(on_event),
    });
    let coordinator = run.clone();
    let spawned = std::thread::Builder::new()
        .name("sticker-batch".into())
        .spawn(move || coordinator.coordinate());
    if spawned.is_err() {
        run.finish("Не удалось запустить обработку");
    }
    Batch { cancel }
}

struct Run {
    tools: Tools,
    files: Vec<SourceFile>,
    settings: Settings,
    names: Names,
    cancel: Arc<AtomicBool>,
    /// Which files have got their final status.
    reported: Vec<AtomicBool>,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
}

/// One file to convert.
struct Task {
    index: usize,
    kind: OutputKind,
    output: PathBuf,
}

impl Run {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Sends the last status of a file, once.
    fn report(&self, index: usize, status: FileStatus) {
        if !self.reported[index].swap(true, Ordering::SeqCst) {
            // A panicking receiver must not keep `Finished` from being sent.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                (self.on_event)(Event::File { index, status });
            }));
        }
    }

    fn coordinate(&self) {
        let _ = catch_unwind(AssertUnwindSafe(|| self.convert_all()));
        self.finish("Внутренняя ошибка при обработке");
    }

    fn finish(&self, leftover: &str) {
        for index in 0..self.files.len() {
            let status = if self.cancelled() {
                FileStatus::Cancelled
            } else {
                FileStatus::Failed(leftover.into())
            };
            self.report(index, status);
        }
        let _ = catch_unwind(AssertUnwindSafe(|| (self.on_event)(Event::Finished)));
    }

    /// Creates the output folder and marks it as ours, so that a later scan
    /// does not pick up the results. A folder with other things in it is not
    /// marked: it may be where the sources are.
    fn prepare_folder(&self) -> std::io::Result<()> {
        let folder = &self.settings.output_dir;
        std::fs::create_dir_all(folder)?;
        let empty = std::fs::read_dir(folder)?
            .filter_map(Result::ok)
            .all(|entry| entry.file_name() == ".DS_Store");
        if empty {
            scan::write_marker(folder)?;
        }
        Ok(())
    }

    fn convert_all(&self) {
        let folder = self.prepare_folder();
        let mut tasks = Vec::new();
        // Names are chosen here, in list order, so they do not depend on timing.
        for (index, file) in self.files.iter().enumerate() {
            match self.settings.mode.output_for(file.media) {
                None => self.report(
                    index,
                    FileStatus::Skipped(
                        "Это неподвижная картинка: для видеостикера нужно видео или анимация"
                            .into(),
                    ),
                ),
                Some(_) if folder.is_err() => self.report(
                    index,
                    FileStatus::Failed("Не удалось создать папку для результатов".into()),
                ),
                Some(kind) => tasks.push(Task {
                    index,
                    kind,
                    output: self.names.reserve(&file.path, kind.extension()),
                }),
            }
        }

        let cpus = std::thread::available_parallelism().map_or(2, usize::from);
        // libvpx runs several threads itself: one worker per two cores.
        let workers = (cpus / 2).max(1).min(tasks.len());
        let threads = (cpus / workers.max(1)).clamp(2, 8);
        let next = AtomicUsize::new(0);
        let work = || {
            while let Some(task) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                let status = catch_unwind(AssertUnwindSafe(|| self.convert(task, threads)))
                    .unwrap_or_else(|_| {
                        FileStatus::Failed("Внутренняя ошибка при обработке файла".into())
                    });
                self.report(task.index, status);
            }
        };
        std::thread::scope(|scope| {
            let spawned = (0..workers)
                .filter(|_| {
                    std::thread::Builder::new()
                        .name("sticker-worker".into())
                        .spawn_scoped(scope, work)
                        .is_ok()
                })
                .count();
            if spawned == 0 {
                work();
            }
        });
    }

    fn convert(&self, task: &Task, threads: usize) -> FileStatus {
        match self.try_convert(task, threads) {
            Ok(status) => status,
            Err(_) if self.cancelled() => FileStatus::Cancelled,
            Err(Failure::Cancelled) => FileStatus::Cancelled,
            Err(Failure::Message(text)) => FileStatus::Failed(text),
        }
    }

    fn try_convert(&self, task: &Task, threads: usize) -> Result<FileStatus, Failure> {
        if self.cancelled() {
            return Err(Failure::Cancelled);
        }
        let index = task.index;
        let source = &self.files[index].path;
        let mut shown = 0.0f32;
        let mut progress = |value: f32| {
            let value = value.clamp(0.0, 1.0);
            if value == 0.0 || value >= shown + 0.01 {
                shown = value;
                (self.on_event)(Event::File {
                    index,
                    status: FileStatus::Running(value),
                });
            }
        };
        progress(0.0);

        let job = Job {
            tools: &self.tools,
            source,
            kind: task.kind,
            fit: self.settings.emoji_fit,
            threads,
            cancel: &self.cancel,
        };
        let folder = &self.settings.output_dir;
        let (temp, bytes, speed) = if task.kind.is_video() {
            convert::video(&job, folder, &mut progress)?
        } else {
            let (temp, bytes) = convert::still(&job, folder)?;
            (temp, bytes, 1.0)
        };

        if let Err(problems) = sticker_verify::verify(&self.tools, &temp.0, task.kind) {
            return Err(Failure::Message(format!(
                "Результат не прошёл проверку: {}",
                problems.join("; ")
            )));
        }
        if self.cancelled() {
            return Err(Failure::Cancelled);
        }
        let output =
            self.names
                .publish(&temp.0, task.output.clone(), source, task.kind.extension())?;
        Ok(FileStatus::Done {
            output,
            bytes,
            speed,
        })
    }
}
