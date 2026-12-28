//! In-app updates.
//!
//! The newest GitHub release carries `update.json`, signed with the developer's
//! ed25519 key. At most once a day the app reads it; nothing is downloaded or
//! installed before the user presses a button. Without a public key in
//! [`manifest::PUBLIC_KEY`] all of this is off.
//!
//! Every later version must keep two promises to the helper of this one: it
//! accepts [`UPDATED_FLAG`], and then writes the `launched` and `started` files
//! (see `install/mac` and `mac_swap.sh`). Without them macOS goes back to the
//! old version.

mod fetch;
mod install;
mod manifest;
mod view;

use std::fs::{self, File, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;

use fetch::{Client, Error};
use manifest::{Release, Trust, Version};
pub use view::{footer, strip};

const UPDATED_FLAG: &str = "--updated";
/// Left by a helper that could not install the new version.
const FAILED_MARK: &str = "update-failed";
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const MANIFEST: &str = "update.json";
const SIGNATURE: &str = "update.json.sig";

fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the workspace version is x.y.z")
}

#[derive(Debug)]
struct Config {
    trust: Trust,
    /// Where `update.json` and its signature are.
    base: String,
    plain_http: bool,
    data: PathBuf,
    /// Instead of the user's Trash. Only set by debug builds.
    trash: Option<PathBuf>,
    /// Given to the new app when the helper opens it. Only set by debug builds.
    pass_env: Vec<(String, String)>,
}

impl Config {
    /// `None`: the updater is off.
    fn load() -> Option<Self> {
        #[allow(unused_mut)]
        let mut key = manifest::PUBLIC_KEY.to_string();
        #[allow(unused_mut)]
        let mut base = manifest::LATEST_URL.to_string();
        #[allow(unused_mut)]
        let mut prefix = manifest::DOWNLOAD_PREFIX.to_string();
        #[allow(unused_mut)]
        let (mut plain_http, mut trash, mut pass_env) = (false, None, Vec::new());
        // For a local test server with a throwaway key. Release builds do not
        // even contain the names of these variables.
        #[cfg(debug_assertions)]
        {
            for name in [
                "STICKGO_UPDATE_URL",
                "STICKGO_UPDATE_KEY",
                "STICKGO_UPDATE_DATA",
                "STICKGO_UPDATE_TRASH",
            ] {
                if let Ok(value) = std::env::var(name) {
                    pass_env.push((name.to_string(), value.clone()));
                    match name {
                        "STICKGO_UPDATE_URL" => {
                            base = value.clone();
                            prefix = value;
                            plain_http = true;
                        }
                        "STICKGO_UPDATE_KEY" => key = value,
                        "STICKGO_UPDATE_TRASH" => trash = Some(PathBuf::from(value)),
                        _ => {}
                    }
                }
            }
        }
        Some(Self {
            trust: Trust {
                key: manifest::hex(&key)?,
                prefix,
                current: current_version(),
            },
            base,
            plain_http,
            data: data_dir()?,
            trash,
            pass_env,
        })
    }
}

/// Where the log, the last answer and the downloads are kept.
fn data_dir() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("STICKGO_UPDATE_DATA") {
        return Some(folder.into());
    }
    let folder = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    };
    Some(folder.join("StickGo"))
}

fn write_log(data: &Path, text: &str) {
    let _ = fs::create_dir_all(data);
    let path = data.join("update.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut file) = File::options().create(true).append(true).open(path) {
        let _ = writeln!(file, "{} {text}", timestamp(unix_now()));
    }
}

/// `2026-12-28 19:52:43Z`, without a date library.
fn timestamp(seconds: u64) -> String {
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // Days to a calendar date, counted in 400-year cycles that start in March.
    let days = days + 719_468;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + days / 146_097 * 400 + u64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        second / 3600,
        second / 60 % 60,
        second % 60
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Called before anything else in `main`. True: this process was the helper of
/// an update and has nothing more to do.
pub fn at_start() -> bool {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.first().is_some_and(|a| a == install::HELPER_FLAG) {
        install::run_helper(&args[1..]);
        return true;
    }
    if args.iter().any(|a| a == UPDATED_FLAG) {
        if let Some(data) = data_dir() {
            let _ = fs::write(data.join("launched"), std::process::id().to_string());
        }
    }
    false
}

/// Tells open copies of the app apart, so that one does not replace the program
/// under another, or delete its download.
struct Instance(Option<File>);

impl Instance {
    fn new(data: &Path) -> Self {
        let _ = fs::create_dir_all(data);
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join("instance.lock"))
            .ok()
            .filter(|file| file.lock_shared().is_ok());
        Self(file)
    }

    fn others(&self) -> bool {
        let Some(file) = &self.0 else {
            return false;
        };
        let _ = file.unlock();
        let others = matches!(file.try_lock(), Err(TryLockError::WouldBlock));
        let _ = file.unlock();
        let _ = file.lock_shared();
        others
    }
}

/// The last answer of GitHub, kept so that a known update is shown at once.
fn cached(config: &Config) -> Option<Release> {
    let body = fs::read(config.data.join(MANIFEST)).ok()?;
    let signature = fs::read(config.data.join(SIGNATURE)).ok()?;
    let release = manifest::read(&body, &signature, &config.trust)
        .ok()
        .flatten();
    if release.is_none() {
        let _ = fs::remove_file(config.data.join(MANIFEST));
        let _ = fs::remove_file(config.data.join(SIGNATURE));
    }
    release
}

fn check_due(data: &Path, now: u64) -> bool {
    let last = fs::read_to_string(data.join("last-check"))
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    // A time in the future means the clock was turned back.
    last.is_none_or(|last| last > now || now - last >= CHECK_EVERY.as_secs())
}

/// Asks what the newest release is.
fn look(config: &Config, cancel: &AtomicBool) -> Result<Option<Release>, Error> {
    let client = Client {
        plain_http: config.plain_http,
    };
    let url = |name: &str| format!("{}{name}", config.base);
    let body = client.bytes(&url(MANIFEST), manifest::MANIFEST_LIMIT, cancel)?;
    let signature = client.bytes(&url(SIGNATURE), manifest::SIGNATURE_LIMIT, cancel)?;
    let release = manifest::read(&body, &signature, &config.trust)?;
    let _ = fs::create_dir_all(&config.data);
    let _ = fs::write(config.data.join(MANIFEST), &body);
    let _ = fs::write(config.data.join(SIGNATURE), &signature);
    let _ = fs::write(config.data.join("last-check"), unix_now().to_string());
    Ok(release)
}

/// Downloads and checks the installer; returns what the helper will install.
fn download(
    config: &Config,
    release: &Release,
    folder: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Step),
) -> Result<PathBuf, Error> {
    fs::create_dir_all(folder).map_err(|error| format!("не создалась папка: {error}"))?;
    let name = if cfg!(windows) {
        format!("StickGo-{}-setup.exe", release.version)
    } else {
        format!("StickGo-{}.dmg", release.version)
    };
    let file = folder.join(name);
    let client = Client {
        plain_http: config.plain_http,
    };
    let mut percent = 0;
    client.file(
        &release.url,
        &file,
        release.size,
        &release.sha256,
        cancel,
        &mut |got| {
            let now = got * 100 / release.size;
            if now != percent {
                percent = now;
                progress(Step::Downloading(now as f32 / 100.0));
            }
        },
    )?;
    progress(Step::Checking);
    install::prepare(&file, release.version, cancel)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Downloading(f32),
    Checking,
}

#[derive(Debug, PartialEq)]
enum Stage {
    Offered,
    Working(Step),
    Ready(PathBuf),
    /// The helper is waiting for the window to close.
    Quitting,
    Failed(String),
}

/// What the small line at the bottom says about a check asked for by hand.
#[derive(Debug, PartialEq)]
enum Check {
    Quiet,
    Running,
    UpToDate,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Check,
    Download,
    Cancel,
    Restart,
    Dismiss,
    OpenPage,
}

enum Msg {
    Checked {
        manual: bool,
        result: Result<Option<Release>, Error>,
    },
    Step(u64, Step),
    Done(u64, Result<PathBuf, Error>),
}

pub struct Updater {
    config: Option<Arc<Config>>,
    instance: Option<Instance>,
    offer: Option<Release>,
    stage: Stage,
    /// Why this copy cannot replace itself.
    blocked: Option<String>,
    check: Check,
    /// "Restart" was refused: another copy of the app is open.
    open_twice: bool,
    /// The strip was closed.
    hidden: bool,
    /// Something went wrong that the strip should say without an offer.
    notice: Option<String>,
    /// Only messages of this download count.
    job: u64,
    folder: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    /// A newly installed version has yet to report its first frame.
    report_start: bool,
    /// Debug builds: press the buttons without a mouse.
    auto: bool,
    sender: Sender<Msg>,
    inbox: Receiver<Msg>,
    ctx: egui::Context,
}

impl Updater {
    /// An updater that does nothing until [`Updater::start`].
    pub fn new(ctx: &egui::Context) -> Self {
        let (sender, inbox) = channel();
        Self {
            config: None,
            instance: None,
            offer: None,
            stage: Stage::Offered,
            blocked: None,
            check: Check::Quiet,
            open_twice: false,
            hidden: false,
            notice: None,
            job: 0,
            folder: None,
            cancel: Arc::default(),
            worker: None,
            report_start: false,
            auto: false,
            sender,
            inbox,
            ctx: ctx.clone(),
        }
    }

    /// `quiet` (a demo window): only the debug states below, no network.
    pub fn start(&mut self, quiet: bool) {
        #[cfg(debug_assertions)]
        if let Ok(state) = std::env::var("STICKGO_UPDATE_DEMO") {
            self.demo(&state);
            return;
        }
        #[cfg(debug_assertions)]
        {
            self.auto = std::env::var_os("STICKGO_UPDATE_AUTO").is_some();
        }
        if quiet {
            return;
        }
        self.report_start = std::env::args_os().any(|a| a == UPDATED_FLAG);
        let Some(config) = Config::load() else {
            return;
        };
        self.enable(config);
    }

    fn enable(&mut self, config: Config) {
        let config = Arc::new(config);
        let instance = Instance::new(&config.data);
        if !instance.others() {
            let _ = fs::remove_dir_all(config.data.join("download"));
        }
        if fs::remove_file(config.data.join(FAILED_MARK)).is_ok() {
            self.notice = Some("Обновиться не получилось, осталась прежняя версия".into());
        }
        if let Some(release) = cached(&config) {
            self.offer(release);
        }
        let due = check_due(&config.data, unix_now());
        self.instance = Some(instance);
        self.config = Some(config);
        if due {
            self.look(false);
        }
    }

    fn offer(&mut self, release: Release) {
        self.blocked = install::can_replace().err();
        self.offer = Some(release);
        self.stage = Stage::Offered;
    }

    fn send(sender: &Sender<Msg>, ctx: &egui::Context, msg: Msg) {
        // The receiver is gone only when the app is closing.
        if sender.send(msg).is_ok() {
            ctx.request_repaint();
        }
    }

    fn look(&mut self, manual: bool) {
        let Some(config) = self.config.clone() else {
            return;
        };
        if manual {
            self.check = Check::Running;
            self.hidden = false;
        }
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        thread::spawn(move || {
            let result = look(&config, &AtomicBool::new(false));
            if let Err(error) = &result {
                write_log(&config.data, &format!("проверка: {error:?}"));
            }
            Self::send(&sender, &ctx, Msg::Checked { manual, result });
        });
    }

    fn download(&mut self) {
        let (Some(config), Some(release), None) =
            (self.config.clone(), self.offer.clone(), &self.blocked)
        else {
            return;
        };
        self.job += 1;
        let job = self.job;
        let folder = config
            .data
            .join("download")
            .join(format!("{}-{job}", std::process::id()));
        self.folder = Some(folder.clone());
        self.stage = Stage::Working(Step::Downloading(0.0));
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (sender, ctx) = (self.sender.clone(), self.ctx.clone());
        self.worker = Some(thread::spawn(move || {
            let result = download(&config, &release, &folder, &cancel, &mut |step| {
                Self::send(&sender, &ctx, Msg::Step(job, step));
            });
            // Cancel may arrive after the last check inside.
            let result = if cancel.load(Ordering::Relaxed) {
                Err(Error::Cancelled)
            } else {
                result
            };
            if let Err(error) = &result {
                let _ = fs::remove_dir_all(&folder);
                write_log(
                    &config.data,
                    &format!("загрузка {}: {error:?}", release.version),
                );
            }
            Self::send(&sender, &ctx, Msg::Done(job, result));
        }));
    }

    /// Takes in what the background threads found. `converting` is for the
    /// debug buttons; returns true if the window should close.
    pub fn poll(&mut self, converting: bool) -> bool {
        while let Ok(msg) = self.inbox.try_recv() {
            self.handle(msg);
        }
        if self.auto && !converting && self.blocked.is_none() && self.offer.is_some() {
            match self.stage {
                Stage::Offered => self.download(),
                Stage::Ready(_) => return self.perform(Command::Restart, converting),
                _ => {}
            }
        }
        false
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Checked { manual, result } => {
                let idle = matches!(self.stage, Stage::Offered | Stage::Failed(_));
                match result {
                    Ok(Some(release)) => {
                        self.check = Check::Quiet;
                        if idle {
                            self.offer(release);
                        }
                    }
                    Ok(None) => {
                        if idle {
                            self.offer = None;
                        }
                        if manual {
                            self.check = Check::UpToDate;
                        }
                    }
                    Err(Error::Failed(why)) if manual => self.check = Check::Failed(why),
                    // The daily check keeps quiet.
                    Err(_) => {}
                }
            }
            Msg::Step(job, step) => {
                if job == self.job && matches!(self.stage, Stage::Working(_)) {
                    self.stage = Stage::Working(step);
                }
            }
            Msg::Done(job, result) => {
                if job == self.job && matches!(self.stage, Stage::Working(_)) {
                    self.stage = match result {
                        Ok(staged) => Stage::Ready(staged),
                        Err(Error::Failed(why)) => Stage::Failed(why),
                        Err(Error::Cancelled) => Stage::Offered,
                    };
                }
            }
        }
    }

    /// Does what a button asks. True: close the window, the helper is waiting.
    pub fn perform(&mut self, command: Command, converting: bool) -> bool {
        match command {
            Command::Check => self.look(true),
            Command::Download if !converting => self.download(),
            Command::Cancel => {
                self.cancel.store(true, Ordering::Relaxed);
                self.job += 1;
                self.stage = Stage::Offered;
            }
            Command::Restart if !converting => return self.restart(),
            Command::Download | Command::Restart => {}
            Command::Dismiss => {
                if self.notice.take().is_none() {
                    self.hidden = true;
                }
            }
            Command::OpenPage => open_page(),
        }
        false
    }

    fn restart(&mut self) -> bool {
        let (Some(config), Stage::Ready(staged), Some(folder)) =
            (&self.config, &self.stage, &self.folder)
        else {
            return false;
        };
        self.open_twice = self.instance.as_ref().is_some_and(Instance::others);
        if self.open_twice {
            return false;
        }
        let job = install::Job {
            data: &config.data,
            folder,
            staged,
            current: config.trust.current,
        };
        match install::replace(&job, config.trash.as_deref(), &config.pass_env) {
            Ok(()) => {
                self.stage = Stage::Quitting;
                self.auto = false;
                true
            }
            Err(why) => {
                write_log(&config.data, &format!("замена: {why}"));
                let _ = fs::remove_dir_all(folder);
                self.stage = Stage::Failed(why);
                false
            }
        }
    }

    /// Nothing new may be started: the window is about to close.
    pub fn quitting(&self) -> bool {
        self.stage == Stage::Quitting
    }

    /// The window has been drawn, so a new version works.
    pub fn frame_drawn(&mut self) {
        if std::mem::take(&mut self.report_start) {
            if let Some(data) = data_dir() {
                let _ = fs::write(data.join("started"), "");
            }
        }
    }

    /// Ends a download and removes what it left, unless the helper needs it.
    pub fn shutdown(&mut self) {
        if self.quitting() {
            return;
        }
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !worker.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(50));
            }
        }
        if let Some(folder) = self.folder.take() {
            let _ = fs::remove_dir_all(folder);
        }
    }

    /// A state of the strip to look at, without any server.
    #[cfg(debug_assertions)]
    fn demo(&mut self, state: &str) {
        self.offer = Some(Release {
            version: Version(1, 0, 2),
            notes: "Обновление из самой программы и мелкие исправления.".into(),
            url: String::new(),
            sha256: [0; 32],
            size: 1,
        });
        self.config = Some(Arc::new(Config {
            trust: Trust {
                key: [0; 32],
                prefix: String::new(),
                current: current_version(),
            },
            base: String::new(),
            plain_http: false,
            data: std::env::temp_dir().join("stickgo-demo"),
            trash: None,
            pass_env: Vec::new(),
        }));
        match state {
            "downloading" => self.stage = Stage::Working(Step::Downloading(0.42)),
            "checking" => self.stage = Stage::Working(Step::Checking),
            "ready" => self.stage = Stage::Ready(PathBuf::new()),
            "failed" => self.stage = Stage::Failed("нет связи с GitHub".into()),
            "blocked" => self.blocked = Some("перетащите StickGo в папку «Программы»".into()),
            "uptodate" => {
                self.offer = None;
                self.check = Check::UpToDate;
            }
            _ => {}
        }
    }
}

fn open_page() {
    let program = if cfg!(windows) {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(windows).join("explorer.exe")
    } else {
        PathBuf::from("/usr/bin/open")
    };
    thread::spawn(move || {
        let _ = std::process::Command::new(program)
            .arg(manifest::RELEASE_PAGE)
            .status();
    });
}

#[cfg(test)]
mod tests;
