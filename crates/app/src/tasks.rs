//! Work done off the UI thread. Every result comes back as a `Msg` and wakes the window.

use std::fs;
use std::future::Future;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;

use eframe::egui;
use sticker_core::{Event, Tools};
use sticker_engine::{Batch, ScanResult};

use crate::state::{candidate, free_name, OutputPlan, PrepareJob, Root, ScanJob, StartJob};

pub enum Msg {
    Scanned {
        generation: u64,
        roots: Vec<Root>,
        result: ScanResult,
    },
    ScanFailed {
        generation: u64,
    },
    /// A file or folder dialog closed. Empty if the user cancelled.
    PickedInputs(Vec<PathBuf>),
    PickedOutput(Option<PathBuf>),
    /// The folder that would be created for `plan` right now.
    Probed {
        plan: OutputPlan,
        folder: PathBuf,
    },
    Prepared {
        generation: u64,
        folder: Result<PathBuf, String>,
    },
    Engine {
        generation: u64,
        event: Event,
    },
}

/// Sends a result to the window and asks it to repaint.
#[derive(Clone)]
pub struct Bus {
    sender: Sender<Msg>,
    ctx: egui::Context,
}

impl Bus {
    pub fn new(sender: Sender<Msg>, ctx: egui::Context) -> Self {
        Self { sender, ctx }
    }

    pub fn send(&self, msg: Msg) {
        // The receiver is gone only when the app is closing.
        if self.sender.send(msg).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub fn scan(bus: Bus, tools: Tools, job: ScanJob) {
    thread::spawn(move || {
        let ScanJob { generation, inputs } = job;
        let outcome = std::panic::catch_unwind(|| {
            let roots = inputs
                .iter()
                .map(|path| Root {
                    path: path.clone(),
                    is_dir: path.is_dir(),
                })
                .collect();
            (roots, sticker_engine::scan(&tools, &inputs))
        });
        bus.send(match outcome {
            Ok((roots, result)) => Msg::Scanned {
                generation,
                roots,
                result,
            },
            Err(_) => Msg::ScanFailed { generation },
        });
    });
}

pub fn convert(bus: Bus, tools: Tools, job: StartJob) -> Batch {
    let generation = job.generation;
    sticker_engine::start(tools, job.files, job.settings, move |event| {
        bus.send(Msg::Engine { generation, event });
    })
}

pub fn probe_output(bus: Bus, plan: OutputPlan) {
    thread::spawn(move || {
        let folder = match &plan {
            OutputPlan::Auto { parent, name } => free_name(parent, name, |p| p.symlink_metadata().is_ok()),
            OutputPlan::Custom(folder) => folder.clone(),
        };
        bus.send(Msg::Probed { plan, folder });
    });
}

pub fn prepare_output(bus: Bus, job: PrepareJob) {
    thread::spawn(move || {
        let folder = create_output(&job.plan);
        bus.send(Msg::Prepared {
            generation: job.generation,
            folder,
        });
    });
}

/// Files that do not count as contents: the engine's marker and Finder's cache.
const HOUSEKEEPING: [&str; 2] = [".sticker-output", ".DS_Store"];

/// Removes a folder we made if no results ended up in it.
pub fn remove_if_empty(folder: PathBuf) {
    thread::spawn(move || remove_empty_folder(&folder));
}

/// The blocking form, for when the app is about to exit.
pub fn remove_empty_folder(folder: &Path) {
    let Ok(mut entries) = fs::read_dir(folder) else {
        return;
    };
    let empty = entries.all(|entry| {
        entry.is_ok_and(|e| HOUSEKEEPING.iter().any(|name| e.file_name() == *name))
    });
    if empty {
        for name in HOUSEKEEPING {
            let _ = fs::remove_file(folder.join(name));
        }
        // `remove_dir` refuses to delete a folder that has anything inside.
        let _ = fs::remove_dir(folder);
    }
}

pub fn open_folder(folder: PathBuf) {
    thread::spawn(move || {
        let _ = opener(&folder).status();
    });
}

#[cfg(not(windows))]
fn opener(folder: &Path) -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.arg(folder);
    command
}

#[cfg(windows)]
fn opener(folder: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut command = Command::new(Path::new(&windows).join("explorer.exe"));
    // Explorer takes a comma as a separator unless the path is in quotes,
    // which a Windows path cannot contain.
    let mut quoted = std::ffi::OsString::from("\"");
    quoted.push(folder);
    quoted.push("\"");
    command.raw_arg(quoted);
    command
}

/// Creates the folder and proves that files can be written into it.
fn create_output(plan: &OutputPlan) -> Result<PathBuf, String> {
    match plan {
        OutputPlan::Auto { parent, name } => {
            for attempt in 1..10_000 {
                let folder = candidate(parent, name, attempt);
                match fs::create_dir(&folder) {
                    Ok(()) => {
                        return match check_writable(&folder) {
                            Ok(()) => Ok(folder),
                            Err(error) => {
                                let _ = fs::remove_dir(&folder);
                                Err(explain(parent, &error))
                            }
                        };
                    }
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(explain(parent, &error)),
                }
            }
            Err("Не удалось подобрать свободное имя папки. Выберите папку вручную.".into())
        }
        OutputPlan::Custom(folder) => fs::create_dir_all(folder)
            .and_then(|()| check_writable(folder))
            .map(|()| folder.clone())
            .map_err(|error| explain(folder, &error)),
    }
}

fn check_writable(folder: &Path) -> io::Result<()> {
    let probe = folder.join(format!(".stickgo-{}", std::process::id()));
    fs::File::options().write(true).create_new(true).open(&probe)?;
    fs::remove_file(probe)
}

fn explain(folder: &Path, error: &io::Error) -> String {
    let reason = match error.kind() {
        ErrorKind::PermissionDenied => "нет прав на запись".to_string(),
        ErrorKind::ReadOnlyFilesystem => "диск доступен только для чтения".to_string(),
        ErrorKind::StorageFull => "на диске нет места".to_string(),
        ErrorKind::NotFound => "папка не найдена".to_string(),
        _ => error.to_string(),
    };
    format!(
        "Нельзя сохранить в «{}»: {reason}. Выберите другую папку.",
        folder.display()
    )
}

#[derive(Clone, Copy)]
pub enum Pick {
    InputFolders,
    InputFiles,
    OutputFolder,
}

/// Shows a native sheet on the window. Must be called on the UI thread; it returns at once.
pub fn pick(bus: Bus, parent: &eframe::Frame, what: Pick) {
    let dialog = rfd::AsyncFileDialog::new().set_parent(parent);
    match what {
        Pick::InputFolders => {
            let future = dialog.set_title("Папки с картинками и видео").pick_folders();
            wait(bus, future, |picked| Msg::PickedInputs(paths(picked)));
        }
        Pick::InputFiles => {
            let future = dialog.set_title("Картинки и видео").pick_files();
            wait(bus, future, |picked| Msg::PickedInputs(paths(picked)));
        }
        Pick::OutputFolder => {
            let future = dialog
                .set_title("Куда сохранить результат")
                .set_can_create_directories(true)
                .pick_folder();
            wait(bus, future, |picked| {
                Msg::PickedOutput(picked.map(|handle| handle.path().to_path_buf()))
            });
        }
    }
}

fn paths(picked: Option<Vec<rfd::FileHandle>>) -> Vec<PathBuf> {
    picked
        .unwrap_or_default()
        .iter()
        .map(|handle| handle.path().to_path_buf())
        .collect()
}

fn wait<T: 'static>(
    bus: Bus,
    future: impl Future<Output = T> + Send + 'static,
    then: impl FnOnce(T) -> Msg + Send + 'static,
) {
    thread::spawn(move || bus.send(then(block_on(future))));
}

struct Unpark(thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sticker-app-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_a_new_folder_each_time() {
        let root = scratch("new");
        let plan = OutputPlan::Auto {
            parent: root.clone(),
            name: "cats_стикеры".into(),
        };
        assert_eq!(create_output(&plan).unwrap(), root.join("cats_стикеры"));
        assert_eq!(create_output(&plan).unwrap(), root.join("cats_стикеры 2"));
        assert_eq!(fs::read_dir(root.join("cats_стикеры")).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn says_when_a_location_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("readonly");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o500)).unwrap();
        let auto = create_output(&OutputPlan::Auto {
            parent: root.clone(),
            name: "x".into(),
        });
        let custom = create_output(&OutputPlan::Custom(root.clone()));
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        for result in [auto, custom] {
            let message = result.unwrap_err();
            assert!(message.contains("нет прав на запись"), "{message}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_folder_without_results_is_removed() {
        let root = scratch("empty");
        let empty = root.join("empty");
        let full = root.join("full");
        for folder in [&empty, &full] {
            fs::create_dir(folder).unwrap();
            fs::write(folder.join(".sticker-output"), b"").unwrap();
        }
        fs::write(full.join("cat.webm"), b"x").unwrap();
        remove_empty_folder(&empty);
        remove_empty_folder(&full);
        assert!(!empty.exists());
        assert!(full.join(".sticker-output").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn block_on_waits_for_a_wake_from_another_thread() {
        struct Later(bool);
        impl Future for Later {
            type Output = u8;
            fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u8> {
                if self.0 {
                    return Poll::Ready(7);
                }
                self.0 = true;
                let waker = cx.waker().clone();
                thread::spawn(move || waker.wake());
                Poll::Pending
            }
        }
        assert_eq!(block_on(Later(false)), 7);
    }
}
