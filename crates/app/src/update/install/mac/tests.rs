//! The swap script on fake bundles, with a stand-in for `/usr/bin/open`.

use super::*;
use std::os::unix::fs::PermissionsExt;

/// Spaces, quotes, `%`, `$` and Cyrillic: whatever a user's folder may hold.
const AWKWARD: &str = "Мои \"программы\" 100% 'a' $(x)";

struct Fixture {
    root: PathBuf,
    data: PathBuf,
    folder: PathBuf,
    staged: PathBuf,
    bundle: PathBuf,
    trash: PathBuf,
}

fn bundle_with(path: &Path, text: &str) {
    let macos = path.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    fs::write(macos.join("stickgo"), text).unwrap();
}

fn content(bundle: &Path) -> String {
    fs::read_to_string(bundle.join("Contents/MacOS/stickgo")).unwrap()
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir()
            .join(format!("stickgo-swap-{name}-{}", std::process::id()))
            .join(AWKWARD);
        let _ = fs::remove_dir_all(&root);
        let data = root.join("data");
        let folder = data.join("download/1");
        let fixture = Self {
            staged: folder.join(BUNDLE_NAME),
            bundle: root.join("apps").join(BUNDLE_NAME),
            trash: root.join("trash"),
            data,
            folder,
            root,
        };
        bundle_with(&fixture.bundle, "old");
        bundle_with(&fixture.staged, "new");
        fixture
    }

    /// Runs the swap; `opener` is the body of the script playing `open`.
    fn swap(&self, opener: &str) -> bool {
        let path = self.root.join("opener");
        let script = format!(
            "#!/bin/bash\ndata='{}'\n{opener}\n",
            self.data.display().to_string().replace('\'', r"'\''")
        );
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let job = Job {
            data: &self.data,
            folder: &self.folder,
            staged: &self.staged,
            current: Version(1, 0, 1),
        };
        // A process that has already ended stands for the app that quit.
        let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
        let pid = gone.id();
        gone.wait().unwrap();
        swap_command(&job, pid, &self.bundle, &self.trash, &path, 10)
            .status()
            .unwrap()
            .success()
    }

    fn assert_old_is_back(&self) {
        assert_eq!(content(&self.bundle), "old");
        assert!(self.data.join("update-failed").exists());
        assert!(!self.folder.exists(), "the download is removed");
        let left: Vec<_> = fs::read_dir(self.bundle.parent().unwrap())
            .unwrap()
            .collect();
        assert_eq!(left.len(), 1, "no hidden copy stays");
        assert!(fs::read_to_string(self.data.join("update.log"))
            .unwrap()
            .contains("возвращаю"));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.root.parent().unwrap());
    }
}

#[test]
fn the_new_bundle_takes_the_place_of_the_old() {
    let fixture = Fixture::new("good");
    assert!(fixture.swap(r#"echo $$ >"$data/launched"; : >"$data/started""#));
    assert_eq!(content(&fixture.bundle), "new");
    assert!(!fixture.folder.exists());
    assert!(!fixture.data.join("update-failed").exists());
    let trashed: Vec<_> = fs::read_dir(&fixture.trash).unwrap().flatten().collect();
    assert_eq!(trashed.len(), 1);
    assert!(trashed[0]
        .file_name()
        .to_string_lossy()
        .starts_with("StickGo 1.0.1 ("));
    assert_eq!(content(&trashed[0].path()), "old");
}

#[test]
fn a_new_app_that_does_not_open_brings_the_old_one_back() {
    let fixture = Fixture::new("open-fails");
    // Refuses only the new app, so the old one can be started again.
    assert!(!fixture.swap(r#"[[ "$*" == *--updated* ]] && exit 1; exit 0"#));
    fixture.assert_old_is_back();
}

#[test]
fn a_new_app_that_dies_at_start_brings_the_old_one_back() {
    let fixture = Fixture::new("crash");
    assert!(!fixture.swap(
        r#"[[ "$*" == *--updated* ]] && { /usr/bin/true & echo $! >"$data/launched"; wait; }; exit 0"#
    ));
    fixture.assert_old_is_back();
}

#[test]
fn a_new_app_that_never_runs_brings_the_old_one_back() {
    let fixture = Fixture::new("silent");
    assert!(!fixture.swap("exit 0"));
    fixture.assert_old_is_back();
}

#[test]
fn a_missing_download_brings_the_old_one_back() {
    let fixture = Fixture::new("missing");
    fs::remove_dir_all(&fixture.staged).unwrap();
    assert!(!fixture.swap("exit 0"));
    assert_eq!(content(&fixture.bundle), "old");
}

#[test]
fn only_an_installed_bundle_can_be_replaced() {
    let fixture = Fixture::new("place");
    let exe = fixture.bundle.join("Contents/MacOS/stickgo");
    assert_eq!(check_place(&exe).unwrap(), fixture.bundle);
    assert!(check_place(&fixture.root.join("target/debug/stickgo")).is_err());
    let moved = fixture
        .root
        .join("AppTranslocation/X/d/StickGo.app/Contents/MacOS/stickgo");
    assert!(check_place(&moved).unwrap_err().contains("Программы"));
    let apps = fixture.bundle.parent().unwrap();
    fs::set_permissions(apps, fs::Permissions::from_mode(0o555)).unwrap();
    let refused = check_place(&exe);
    fs::set_permissions(apps, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(refused.unwrap_err().contains("прав"));
}
