//! The updater against a small web server on this machine.

use super::manifest::tests::{key, manifest as manifest_of, sign};
use super::*;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;

/// What the server does with a path.
#[derive(Clone)]
enum Page {
    Whole(Vec<u8>),
    /// No `Content-Length`: the size is only known at the end.
    Unsized(Vec<u8>),
    /// A first piece, then silence.
    Stalls(Vec<u8>),
}

fn serve(pages: HashMap<&'static str, Page>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let pages = pages.clone();
            thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let mut header = String::new();
                while reader.read_line(&mut header).unwrap() > 2 {
                    header.clear();
                }
                let path = request.split(' ').nth(1).unwrap_or("/");
                let mut out = reader.into_inner();
                let ok = "HTTP/1.1 200 OK\r\nConnection: close\r\n";
                let _ = match pages.get(&path[1..]) {
                    None => out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"),
                    Some(Page::Whole(body)) => {
                        write!(out, "{ok}Content-Length: {}\r\n\r\n", body.len())
                            .and_then(|()| out.write_all(body))
                    }
                    Some(Page::Unsized(body)) => {
                        write!(out, "{ok}\r\n").and_then(|()| out.write_all(body))
                    }
                    Some(Page::Stalls(body)) => {
                        let done = write!(out, "{ok}Content-Length: 1000000\r\n\r\n")
                            .and_then(|()| out.write_all(body));
                        thread::sleep(Duration::from_secs(60));
                        done
                    }
                };
            });
        }
    });
    base
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "stickgo-update-{name}-{} 100% 'ы'",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const BODY: &[u8] = b"pretend this is an installer";

fn checksum(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn get(page: Page, size: usize, sha256: [u8; 32], folder: &Folder) -> Result<(), Error> {
    let base = serve(HashMap::from([("file", page)]));
    let target = folder.0.join("file");
    let result = Client { plain_http: true }.file(
        &format!("{base}file"),
        &target,
        size as u64,
        &sha256,
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert_eq!(
        target.exists(),
        result.is_ok(),
        "nothing is left after a failure"
    );
    result
}

#[test]
fn a_file_arrives_whole() {
    let folder = Folder::new("whole");
    let page = Page::Whole(BODY.to_vec());
    get(page, BODY.len(), checksum(BODY), &folder).unwrap();
    assert_eq!(fs::read(folder.0.join("file")).unwrap(), BODY);
}

#[test]
fn a_wrong_checksum_is_refused() {
    let folder = Folder::new("sha");
    let page = Page::Whole(BODY.to_vec());
    assert!(get(page, BODY.len(), checksum(b"other"), &folder).is_err());
}

#[test]
fn an_oversized_or_short_file_is_refused() {
    let folder = Folder::new("size");
    let big = vec![1; 300_000];
    for page in [Page::Whole(big.clone()), Page::Unsized(big.clone())] {
        let error = get(page, 1000, checksum(&big), &folder).unwrap_err();
        assert!(format!("{error:?}").contains("большой"), "{error:?}");
    }
    let page = Page::Unsized(BODY.to_vec());
    assert!(get(page, BODY.len() + 1, checksum(BODY), &folder).is_err());
}

#[test]
fn cancel_stops_a_stalled_download() {
    let folder = Folder::new("cancel");
    let base = serve(HashMap::from([("file", Page::Stalls(BODY.to_vec()))]));
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        flag.store(true, Ordering::Relaxed);
    });
    let target = folder.0.join("file");
    let start = Instant::now();
    let result = Client { plain_http: true }.file(
        &format!("{base}file"),
        &target,
        1_000_000,
        &[0; 32],
        &cancel,
        &mut |_| {},
    );
    assert_eq!(result, Err(Error::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(!target.exists());
}

#[test]
fn plain_http_is_refused_outside_tests() {
    let base = serve(HashMap::from([("file", Page::Whole(BODY.to_vec()))]));
    let client = Client { plain_http: false };
    let result = client.bytes(&format!("{base}file"), 100, &AtomicBool::new(false));
    assert!(result.is_err());
}

fn config(base: &str, data: &Path) -> Config {
    Config {
        trust: Trust {
            key: key().verifying_key().to_bytes(),
            prefix: base.to_string(),
            current: Version(1, 0, 1),
        },
        base: base.to_string(),
        plain_http: true,
        data: data.to_path_buf(),
        trash: None,
        pass_env: Vec::new(),
    }
}

/// A server with a signed manifest of `version`; `break_it` edits it afterwards.
fn release_server(version: &str, break_it: fn(&mut Vec<u8>)) -> String {
    // The address has to be known before the manifest can name it.
    let files = serve(HashMap::from([("file", Page::Whole(BODY.to_vec()))]));
    let digest: String = checksum(BODY).iter().map(|b| format!("{b:02x}")).collect();
    let mut body = manifest_of(version, &format!("{files}file"), BODY.len() as u64, &digest);
    let signature = sign(&body);
    break_it(&mut body);
    serve(HashMap::from([
        (MANIFEST, Page::Whole(body)),
        (SIGNATURE, Page::Whole(signature)),
    ]))
}

/// The installer is on another local port, so the trusted prefix is read from
/// the manifest; the prefix rule itself is tested in `manifest`.
fn ask(base: &str, data: &Path) -> Result<Option<Release>, Error> {
    let body = Client { plain_http: true }.bytes(
        &format!("{base}{MANIFEST}"),
        manifest::MANIFEST_LIMIT,
        &AtomicBool::new(false),
    )?;
    let text = String::from_utf8_lossy(&body);
    let start = text.find("http://").expect("a url");
    let end = start + text[start..].find("file").expect("a file name");
    let mut config = config(base, data);
    config.trust.prefix = text[start..end].to_string();
    look(&config, &AtomicBool::new(false))
}

#[test]
fn a_check_takes_only_what_is_signed_and_newer() {
    let folder = Folder::new("check");
    let data = &folder.0;

    let broken = release_server("1.0.2", |body| body.push(b' '));
    assert!(ask(&broken, data).is_err());
    assert!(
        !data.join(MANIFEST).exists(),
        "an unsigned answer is not kept"
    );
    assert!(check_due(data, unix_now()), "a failed check does not count");

    let same = release_server("1.0.1", |_| {});
    assert_eq!(ask(&same, data).unwrap(), None);

    let newer = release_server("1.0.2", |_| {});
    let release = ask(&newer, data).unwrap().unwrap();
    assert_eq!(release.version, Version(1, 0, 2));
    assert!(data.join(MANIFEST).exists() && data.join(SIGNATURE).exists());
    assert!(!check_due(data, unix_now()));
}

#[test]
fn a_release_without_a_manifest_is_a_plain_error() {
    let folder = Folder::new("none");
    let base = serve(HashMap::new());
    let error = look(&config(&base, &folder.0), &AtomicBool::new(false)).unwrap_err();
    assert!(format!("{error:?}").contains("GitHub"), "{error:?}");
}

#[test]
fn the_daily_check_comes_once_a_day() {
    let folder = Folder::new("daily");
    let now = 1_000_000;
    assert!(check_due(&folder.0, now));
    fs::write(folder.0.join("last-check"), now.to_string()).unwrap();
    assert!(!check_due(&folder.0, now + 100));
    assert!(check_due(&folder.0, now + CHECK_EVERY.as_secs()));
    assert!(check_due(&folder.0, now - 100), "the clock was turned back");
}

#[test]
fn the_log_has_readable_times() {
    assert_eq!(timestamp(0), "1970-01-01 00:00:00Z");
    assert_eq!(timestamp(951_782_400), "2000-02-29 00:00:00Z");
    assert_eq!(timestamp(1_798_476_829), "2026-12-28 16:53:49Z");
}

#[test]
fn another_open_copy_is_noticed() {
    let folder = Folder::new("instance");
    let first = Instance::new(&folder.0);
    assert!(!first.others());
    let second = Instance::new(&folder.0);
    assert!(first.others() && second.others());
    drop(second);
    assert!(!first.others());
}

fn offered() -> Updater {
    let mut updater = Updater::new(&egui::Context::default());
    updater.offer = Some(Release {
        version: Version(1, 0, 2),
        notes: "Заметки".into(),
        url: String::new(),
        sha256: [0; 32],
        size: 1,
    });
    updater.config = Some(Arc::new(config(
        "http://127.0.0.1:1/",
        Path::new("/nowhere"),
    )));
    updater
}

#[test]
fn only_a_check_by_hand_reports_a_failure() {
    let mut updater = Updater::new(&egui::Context::default());
    let checked = |manual, result| Msg::Checked { manual, result };
    updater.handle(checked(false, Err("нет связи".into())));
    assert_eq!(updater.check, Check::Quiet);
    updater.handle(checked(false, Ok(None)));
    assert_eq!(updater.check, Check::Quiet);
    updater.handle(checked(true, Err("нет связи".into())));
    assert_eq!(updater.check, Check::Failed("нет связи".into()));
    updater.handle(checked(true, Ok(None)));
    assert_eq!(updater.check, Check::UpToDate);
}

#[test]
fn nothing_is_installed_while_converting() {
    let mut updater = offered();
    assert!(!updater.perform(Command::Download, true));
    assert_eq!(updater.stage, Stage::Offered);
    updater.stage = Stage::Ready(PathBuf::from("/nowhere"));
    updater.folder = Some(PathBuf::from("/nowhere"));
    assert!(!updater.perform(Command::Restart, true));
    assert_eq!(updater.stage, Stage::Ready(PathBuf::from("/nowhere")));
}

#[test]
fn late_news_of_a_cancelled_download_is_ignored() {
    let mut updater = offered();
    updater.stage = Stage::Working(Step::Downloading(0.5));
    let job = updater.job;
    updater.perform(Command::Cancel, false);
    updater.handle(Msg::Done(job, Ok(PathBuf::from("late"))));
    assert_eq!(updater.stage, Stage::Offered);
}

/// Any colours will do: a click does not look at them.
fn colours() -> crate::theme::Palette {
    let c = egui::Color32::GRAY;
    crate::theme::Palette {
        background: c,
        surface: c,
        hover: c,
        border: c,
        text: c,
        muted: c,
        accent: c,
        accent_fill: c,
        on_accent: c,
        accent_soft: c,
        warn: c,
        danger: c,
        success: c,
    }
}

/// Draws the strip, presses the button called `name`, and returns what it asked for.
fn press(updater: &Updater, converting: bool, name: &str) -> Vec<Command> {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(760.0, 620.0);
    let mut commands = Vec::new();
    let frame = |events: Vec<egui::Event>, commands: &mut Vec<Command>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let p = colours();
            strip(ui, updater, converting, p, commands);
            footer(ui, updater, p, commands);
        });
        // Nothing paints here.
        output.textures_delta.clear();
        output
    };
    frame(Vec::new(), &mut commands);
    let tree = frame(Vec::new(), &mut commands)
        .platform_output
        .accesskit_update
        .expect("accessibility tree");
    let bounds = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(name))
        .and_then(|(_, node)| node.bounds())
        .unwrap_or_else(|| panic!("no button {name}"));
    let at = egui::pos2(
        (bounds.x0 + bounds.x1) as f32 / 2.0,
        (bounds.y0 + bounds.y1) as f32 / 2.0,
    );
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        vec![egui::Event::PointerMoved(at), button(true)],
        &mut commands,
    );
    frame(vec![button(false)], &mut commands);
    commands
}

#[test]
fn the_buttons_of_the_strip_ask_for_what_they_say() {
    let mut updater = offered();
    assert_eq!(press(&updater, false, "Обновить"), [Command::Download]);
    assert_eq!(press(&updater, false, "Закрыть"), [Command::Dismiss]);
    assert_eq!(
        press(&updater, false, "Проверить обновления"),
        [Command::Check]
    );
    // Greyed out while converting.
    assert_eq!(press(&updater, true, "Обновить"), []);
    updater.stage = Stage::Working(Step::Downloading(0.5));
    assert_eq!(press(&updater, false, "Отмена"), [Command::Cancel]);
    updater.stage = Stage::Ready(PathBuf::new());
    assert_eq!(press(&updater, false, "Перезапустить"), [Command::Restart]);
    assert_eq!(press(&updater, true, "Перезапустить"), []);
    updater.blocked = Some("нет прав".into());
    assert_eq!(
        press(&updater, false, "Открыть страницу"),
        [Command::OpenPage]
    );
}
