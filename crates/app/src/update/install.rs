//! What differs between the systems: whether this copy can replace itself, how
//! a downloaded installer is checked, and who replaces the app once it has quit.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

use super::fetch::Error;
use super::manifest::Version;

/// Everything the replacement needs to know.
pub struct Job<'a> {
    /// The app's data folder.
    pub data: &'a Path,
    /// The download folder of this update.
    pub folder: &'a Path,
    /// What [`prepare`] returned.
    pub staged: &'a Path,
    /// Names the old app in the Trash; the Windows installer keeps none.
    #[cfg_attr(windows, allow(dead_code))]
    pub current: Version,
}

/// Creates and removes a file: the only honest test of write access.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".stickgo-write-{}", std::process::id()));
    let ok = fs::File::create(&probe).is_ok();
    let _ = fs::remove_file(probe);
    ok
}

#[cfg(not(windows))]
pub use mac::{can_replace, prepare, replace};
#[cfg(windows)]
pub use windows::{can_replace, prepare, replace, run_helper, HELPER_FLAG};

#[cfg(not(windows))]
mod mac {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::sync::atomic::Ordering;
    use std::thread;
    use std::time::{Duration, Instant};

    pub const BUNDLE_ID: &str = "com.gnar1ybastard.stickgo";
    const BUNDLE_NAME: &str = "StickGo.app";
    const SWAP: &str = include_str!("mac_swap.sh");

    /// `…/Some.app` if `exe` is `…/Some.app/Contents/MacOS/name`.
    fn bundle_of(exe: &Path) -> Option<&Path> {
        let macos = exe.parent()?;
        let contents = macos.parent()?;
        let bundle = contents.parent()?;
        (macos.ends_with("MacOS")
            && contents.ends_with("Contents")
            && bundle.extension().is_some_and(|e| e == "app"))
        .then_some(bundle)
    }

    fn check_place(exe: &Path) -> Result<PathBuf, String> {
        let bundle = bundle_of(exe).ok_or("это не установленная программа StickGo.app")?;
        if bundle
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
        {
            return Err("перетащите StickGo в папку «Программы»".into());
        }
        if !bundle.parent().is_some_and(writable) {
            return Err("нет прав на запись в папку с программой".into());
        }
        Ok(bundle.to_path_buf())
    }

    /// The bundle to replace, or in a few words why it cannot be replaced.
    pub fn can_replace() -> Result<PathBuf, String> {
        let exe = std::env::current_exe()
            .and_then(fs::canonicalize)
            .map_err(|_| "не нашёл саму программу")?;
        check_place(&exe)
    }

    /// Runs a tool to the end, ending it on cancel or after `limit`.
    fn run(
        command: &mut Command,
        limit: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Result<String, Error> {
        let name = command.get_program().to_string_lossy().into_owned();
        let failed = |what: &str| Error::Failed(format!("{name}: {what}"));
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| failed(&error.to_string()))?;
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {}
                Err(error) => return Err(failed(&error.to_string())),
            }
            let cancelled = cancel.is_some_and(|c| c.load(Ordering::Relaxed));
            if cancelled || start.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if cancelled {
                    Error::Cancelled
                } else {
                    failed("не отвечает")
                });
            }
            thread::sleep(Duration::from_millis(50));
        }
        // These tools print a line or two, which fits into the pipe.
        let output = child
            .wait_with_output()
            .map_err(|error| failed(&error.to_string()))?;
        if !output.status.success() {
            return Err(failed("ошибка"));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn tool(path: &str) -> Command {
        Command::new(path)
    }

    fn check_cancel(cancel: &AtomicBool) -> Result<(), Error> {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }

    fn detach(mount: &Path) {
        let minute = Duration::from_secs(60);
        let done = run(
            tool("/usr/bin/hdiutil")
                .args(["detach", "-quiet"])
                .arg(mount),
            minute,
            None,
        );
        if done.is_err() {
            let _ = run(
                tool("/usr/bin/hdiutil")
                    .args(["detach", "-quiet", "-force"])
                    .arg(mount),
                minute,
                None,
            );
        }
    }

    /// Takes the app out of the downloaded image and checks that it is the
    /// StickGo of `version`, unharmed. The image is removed afterwards.
    pub fn prepare(image: &Path, version: Version, cancel: &AtomicBool) -> Result<PathBuf, Error> {
        let folder = image.parent().ok_or("нет папки загрузки")?;
        let mount = folder.join("mount");
        let staged = folder.join(BUNDLE_NAME);
        fs::create_dir(&mount).map_err(|error| error.to_string())?;
        check_cancel(cancel)?;
        // Not interrupted: a half-finished attach could leave the image mounted.
        let attached = run(
            tool("/usr/bin/hdiutil")
                .args(["attach", "-quiet", "-readonly", "-nobrowse", "-noautoopen"])
                .arg("-mountpoint")
                .arg(&mount)
                .arg(image),
            Duration::from_secs(300),
            None,
        );
        if attached.is_err() {
            detach(&mount);
            return Err("образ диска не открылся".into());
        }
        let copied = check_cancel(cancel).and_then(|()| {
            let source = mount.join(BUNDLE_NAME);
            if !fs::symlink_metadata(&source).is_ok_and(|m| m.is_dir()) {
                return Err("в образе нет StickGo.app".into());
            }
            run(
                tool("/usr/bin/ditto").arg(&source).arg(&staged),
                Duration::from_secs(600),
                Some(cancel),
            )
            .map(drop)
        });
        detach(&mount);
        let _ = fs::remove_file(image);
        copied?;
        verify(&staged, version, cancel)?;
        Ok(staged)
    }

    fn verify(bundle: &Path, version: Version, cancel: &AtomicBool) -> Result<(), Error> {
        let plist = bundle.join("Contents/Info.plist");
        let read = |key: &str| {
            run(
                tool("/usr/bin/plutil")
                    .args(["-extract", key, "raw", "-o", "-"])
                    .arg(&plist),
                Duration::from_secs(30),
                Some(cancel),
            )
        };
        if read("CFBundleIdentifier")? != BUNDLE_ID {
            return Err("в образе другая программа".into());
        }
        if read("CFBundleShortVersionString")? != version.to_string() {
            return Err("в образе другая версия".into());
        }
        run(
            tool("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(bundle),
            Duration::from_secs(600),
            Some(cancel),
        )
        .map_err(|error| match error {
            Error::Cancelled => Error::Cancelled,
            Error::Failed(_) => "новая версия повреждена (подпись не сходится)".into(),
        })?;
        Ok(())
    }

    /// The command that swaps the bundles once process `pid` has ended.
    fn swap_command(
        job: &Job,
        pid: u32,
        bundle: &Path,
        trash: &Path,
        opener: &Path,
        ticks: u32,
    ) -> Command {
        let mut command = Command::new("/bin/bash");
        command
            .args(["-c", SWAP, "stickgo-update"])
            .arg(pid.to_string())
            .arg(bundle)
            .arg(job.staged)
            .arg(trash)
            .arg(job.data)
            .arg(job.folder)
            .arg(job.current.to_string())
            .arg(opener)
            .arg(ticks.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Outlives the app that starts it.
            .process_group(0);
        command
    }

    /// Starts the helper that replaces the app after this process has quit.
    pub fn replace(
        job: &Job,
        trash: Option<&Path>,
        pass_env: &[(String, String)],
    ) -> Result<(), String> {
        let bundle = can_replace()?;
        let trash = match trash {
            Some(trash) => trash.to_path_buf(),
            None => {
                PathBuf::from(std::env::var_os("HOME").ok_or("нет домашней папки")?).join(".Trash")
            }
        };
        // A minute for every step.
        let mut command = swap_command(
            job,
            std::process::id(),
            &bundle,
            &trash,
            Path::new("/usr/bin/open"),
            300,
        );
        for (name, value) in pass_env {
            command.arg("--env").arg(format!("{name}={value}"));
        }
        command
            .spawn()
            .map(drop)
            .map_err(|error| format!("не запустился помощник: {error}"))
    }

    #[cfg(test)]
    mod tests;
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::OsString;
    use std::io::Read;
    use std::thread;
    use std::time::Duration;

    pub const HELPER_FLAG: &str = "--apply-update";

    fn install_folder() -> Result<PathBuf, String> {
        let exe = std::env::current_exe().map_err(|_| "не нашёл саму программу")?;
        Ok(exe.parent().ok_or("не нашёл саму программу")?.to_path_buf())
    }

    pub fn can_replace() -> Result<PathBuf, String> {
        let folder = install_folder()?;
        let installed = fs::read_dir(&folder).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                name.starts_with("unins") && name.ends_with(".exe")
            })
        });
        if !installed {
            return Err("это копия из архива, а не установленная программа".into());
        }
        if !writable(&folder) {
            return Err("нет прав на запись в папку с программой".into());
        }
        Ok(folder)
    }

    /// The installer was checked against the signed checksum: nothing to add.
    pub fn prepare(installer: &Path, _: Version, _: &AtomicBool) -> Result<PathBuf, Error> {
        Ok(installer.to_path_buf())
    }

    /// A copy of this program waits in the download folder for the app to quit:
    /// no script, no console window, and no path to quote by hand.
    pub fn replace(job: &Job, _: Option<&Path>, _: &[(String, String)]) -> Result<(), String> {
        let folder = can_replace()?;
        let helper = job.folder.join("stickgo-helper.exe");
        std::env::current_exe()
            .and_then(|exe| fs::copy(exe, &helper))
            .map_err(|error| format!("не скопировался помощник: {error}"))?;
        let child = sticker_core::process::command(&helper)
            .arg(HELPER_FLAG)
            .arg(job.staged)
            .arg(&folder)
            .arg(job.data)
            .current_dir(job.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("не запустился помощник: {error}"))?;
        // The helper reads its input until it closes, which happens when this
        // process ends. Dropping `child` would close it at once.
        std::mem::forget(child);
        Ok(())
    }

    /// The helper's side of [`replace`]: the arguments after the flag.
    pub fn run_helper(args: &[OsString]) {
        let [installer, folder, data] = args else {
            return;
        };
        let (installer, folder, data) = (Path::new(installer), Path::new(folder), Path::new(data));
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        // Windows releases the program file a moment after the pipe.
        thread::sleep(Duration::from_secs(1));

        let mut dir = OsString::from("/DIR=");
        dir.push(folder);
        let mut log = OsString::from("/LOG=");
        log.push(data.join("setup.log"));
        // /SILENT asks nothing and shows only a progress bar.
        let status = Command::new(installer)
            .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .arg(dir)
            .arg(log)
            .status();
        let ok = status.as_ref().is_ok_and(|s| s.success());
        super::super::write_log(data, &format!("установщик закончил: {status:?}"));
        if !ok {
            let _ = fs::write(data.join(super::super::FAILED_MARK), "");
        }
        let _ = fs::remove_file(installer);
        // The new program, or the old one if the installer gave up.
        let _ = Command::new(folder.join("stickgo.exe"))
            .args(ok.then_some(super::super::UPDATED_FLAG))
            .current_dir(folder)
            .spawn();
    }
}
