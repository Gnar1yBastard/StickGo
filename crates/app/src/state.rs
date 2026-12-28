//! Everything the window knows, with no drawing, threads or file system access.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sticker_core::{EmojiFit, Event, FileStatus, MediaKind, Mode, OutputKind, Settings, SourceFile};
use sticker_engine::ScanResult;

/// From this speed-up on, the warning is louder.
pub const STRONG_SPEEDUP: f64 = 5.0;

/// A path the user dropped or picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub enum Source {
    Media(SourceFile),
    /// Unreadable file and why.
    Rejected(String),
}

#[derive(Debug, Clone)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub extension: String,
    pub source: Source,
    /// Set only for files of the current or last batch.
    pub status: Option<FileStatus>,
}

impl Row {
    fn new(path: PathBuf, source: Source) -> Self {
        let text = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned());
        Self {
            name: text(path.file_name()).unwrap_or_else(|| path.display().to_string()),
            extension: text(path.extension()).unwrap_or_default().to_uppercase(),
            path,
            source,
            status: None,
        }
    }

    pub fn media(&self) -> Option<&SourceFile> {
        match &self.source {
            Source::Media(file) => Some(file),
            Source::Rejected(_) => None,
        }
    }

    /// What this file becomes in `mode`; `None` if it will not be converted.
    pub fn output(&self, mode: Mode) -> Option<OutputKind> {
        self.media().and_then(|file| mode.output_for(file.media))
    }

    /// Speed-up the user has to know about, only when the result is a video.
    pub fn speedup(&self, mode: Mode) -> Option<f64> {
        if !self.output(mode)?.is_video() {
            return None;
        }
        let factor = self.media()?.speed_factor();
        (factor > 1.0005).then_some(factor)
    }
}

pub fn skip_reason(mode: Mode, media: MediaKind) -> Option<&'static str> {
    if mode.output_for(media).is_some() {
        return None;
    }
    Some(match media {
        MediaKind::Image => "картинка не подходит для видеостикера",
        MediaKind::Animated => "файл не подходит для этого режима",
    })
}

/// Where the results go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputPlan {
    /// A new folder `parent/name`, with a number added if that name is taken.
    Auto { parent: PathBuf, name: String },
    /// A folder the user chose.
    Custom(PathBuf),
}

/// `parent/name`, then `parent/name 2`, `parent/name 3`, ...
pub fn candidate(parent: &Path, name: &str, attempt: u32) -> PathBuf {
    if attempt <= 1 {
        parent.join(name)
    } else {
        parent.join(format!("{name} {attempt}"))
    }
}

/// First candidate for which `taken` is false.
pub fn free_name(parent: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    (1..10_000)
        .map(|n| candidate(parent, name, n))
        .find(|path| !taken(path))
        .unwrap_or_else(|| candidate(parent, name, 10_000))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScanJob {
    pub generation: u64,
    pub inputs: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct PrepareJob {
    pub generation: u64,
    pub plan: OutputPlan,
}

#[derive(Debug, Clone)]
pub struct StartJob {
    pub generation: u64,
    pub files: Vec<SourceFile>,
    pub settings: Settings,
}

#[derive(Debug)]
struct Run {
    /// Engine index -> row index.
    row_of: Vec<usize>,
    /// The output folder while the engine is running.
    output: Option<PathBuf>,
    cancelling: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    /// The output folder is being created.
    Preparing,
    Running,
    Cancelling,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    /// Will be converted in the current mode.
    pub ready: usize,
    /// Readable, but does not fit the mode.
    pub unfit: usize,
    pub rejected: usize,
    pub sped_up: usize,
    pub strongly_sped_up: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: usize,
    /// Files the scan could not read; they never entered the batch.
    pub unreadable: usize,
    pub bytes: u64,
    pub sped_up: usize,
    pub output: PathBuf,
    pub was_cancelled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub finished: usize,
    pub total: usize,
    pub fraction: f32,
}

#[derive(Debug)]
pub struct Model {
    rows: Vec<Row>,
    seen: HashSet<PathBuf>,
    roots: Vec<Root>,
    mode: Mode,
    emoji_fit: EmojiFit,
    custom_output: Option<PathBuf>,
    list_generation: u64,
    scanning: bool,
    pending: Vec<PathBuf>,
    run_generation: u64,
    run: Option<Run>,
    summary: Option<Summary>,
    error: Option<String>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            seen: HashSet::new(),
            roots: Vec::new(),
            mode: Mode::VideoSticker,
            emoji_fit: EmojiFit::default(),
            custom_output: None,
            list_generation: 0,
            scanning: false,
            pending: Vec::new(),
            run_generation: 0,
            run: None,
            summary: None,
            error: None,
        }
    }
}

impl Model {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn emoji_fit(&self) -> EmojiFit {
        self.emoji_fit
    }
    pub fn custom_output(&self) -> Option<&Path> {
        self.custom_output.as_deref()
    }
    pub fn scanning(&self) -> bool {
        self.scanning
    }
    pub fn summary(&self) -> Option<&Summary> {
        self.summary.as_ref()
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn phase(&self) -> Phase {
        match &self.run {
            None => Phase::Idle,
            Some(run) if run.cancelling => Phase::Cancelling,
            Some(run) if run.output.is_none() => Phase::Preparing,
            Some(_) => Phase::Running,
        }
    }

    /// The folder the engine is writing into right now.
    pub fn running_output(&self) -> Option<&Path> {
        self.run.as_ref()?.output.as_deref()
    }

    /// Settings and the list cannot change while a batch is in progress.
    pub fn locked(&self) -> bool {
        self.run.is_some()
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if !self.locked() && self.mode != mode {
            self.mode = mode;
            self.forget_results();
        }
    }

    pub fn set_emoji_fit(&mut self, fit: EmojiFit) {
        if !self.locked() && self.emoji_fit != fit {
            self.emoji_fit = fit;
            self.forget_results();
        }
    }

    /// `None` returns to the automatic folder next to the source.
    pub fn set_custom_output(&mut self, folder: Option<PathBuf>) {
        if !self.locked() {
            self.custom_output = folder;
            self.summary = None;
            self.error = None;
        }
    }

    fn forget_results(&mut self) {
        for row in &mut self.rows {
            row.status = None;
        }
        self.summary = None;
        self.error = None;
    }

    /// Returns a scan to run now, unless one is already running.
    pub fn add_inputs(&mut self, inputs: Vec<PathBuf>) -> Option<ScanJob> {
        if self.locked() {
            return None;
        }
        self.pending.extend(inputs);
        self.next_scan()
    }

    fn next_scan(&mut self) -> Option<ScanJob> {
        if self.scanning || self.pending.is_empty() {
            return None;
        }
        self.scanning = true;
        Some(ScanJob {
            generation: self.list_generation,
            inputs: std::mem::take(&mut self.pending),
        })
    }

    /// Adds the found files, skipping known ones. Results for a cleared list are dropped.
    pub fn scan_done(&mut self, generation: u64, roots: Vec<Root>, result: ScanResult) -> Option<ScanJob> {
        if generation != self.list_generation {
            return None;
        }
        self.scanning = false;
        for root in roots {
            if !self.roots.contains(&root) {
                self.roots.push(root);
            }
        }
        let mut found: Vec<(PathBuf, Source)> = result
            .files
            .into_iter()
            .map(|file| (file.path.clone(), Source::Media(file)))
            .chain(
                result
                    .rejected
                    .into_iter()
                    .map(|(path, reason)| (path, Source::Rejected(reason))),
            )
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        let before = self.rows.len();
        for (path, source) in found {
            if self.seen.insert(path.clone()) {
                self.rows.push(Row::new(path, source));
            }
        }
        if self.rows.len() != before {
            self.summary = None;
        }
        self.next_scan()
    }

    pub fn scan_failed(&mut self, generation: u64) -> Option<ScanJob> {
        if generation != self.list_generation {
            return None;
        }
        self.scanning = false;
        self.error = Some("Не удалось прочитать файлы. Попробуйте добавить их ещё раз.".into());
        self.next_scan()
    }

    pub fn remove(&mut self, index: usize) {
        if self.locked() || index >= self.rows.len() {
            return;
        }
        let row = self.rows.remove(index);
        self.seen.remove(&row.path);
        self.summary = None;
        if self.rows.is_empty() {
            self.roots.clear();
        }
    }

    pub fn clear(&mut self) {
        if self.locked() {
            return;
        }
        self.rows.clear();
        self.seen.clear();
        self.roots.clear();
        self.pending.clear();
        self.scanning = false;
        self.list_generation += 1;
        self.summary = None;
        self.error = None;
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts {
            total: self.rows.len(),
            ..Counts::default()
        };
        for row in &self.rows {
            if row.media().is_none() {
                counts.rejected += 1;
            } else if row.output(self.mode).is_none() {
                counts.unfit += 1;
            } else {
                counts.ready += 1;
                if let Some(factor) = row.speedup(self.mode) {
                    counts.sped_up += 1;
                    if factor >= STRONG_SPEEDUP {
                        counts.strongly_sped_up += 1;
                    }
                }
            }
        }
        counts
    }

    /// `None` while there is nothing to derive a folder from.
    pub fn output_plan(&self) -> Option<OutputPlan> {
        if let Some(folder) = &self.custom_output {
            return Some(OutputPlan::Custom(folder.clone()));
        }
        let first = &self.rows.first()?.path;
        let suffix = if self.mode == Mode::Emoji { "эмодзи" } else { "стикеры" };
        let file_name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());

        // The outermost dropped folder that holds the first file.
        let folder = self
            .roots
            .iter()
            .filter(|r| r.is_dir && first.starts_with(&r.path))
            .min_by_key(|r| r.path.components().count());
        let (parent, stem) = match folder {
            Some(root) => match (root.path.parent(), file_name(&root.path)) {
                (Some(parent), Some(name)) => (parent.to_path_buf(), Some(name)),
                _ => (root.path.clone(), None),
            },
            None => {
                let parent = first.parent()?.to_path_buf();
                let stem = if self.rows.len() == 1 {
                    first.file_stem().map(|n| n.to_string_lossy().into_owned())
                } else {
                    file_name(&parent)
                };
                (parent, stem)
            }
        };
        let name = match stem {
            Some(stem) => format!("{stem}_{suffix}"),
            None => suffix.to_string(),
        };
        Some(OutputPlan::Auto { parent, name })
    }

    pub fn can_start(&self) -> bool {
        !self.locked()
            && !self.scanning
            && self.rows.iter().any(|row| row.output(self.mode).is_some())
    }

    /// Marks the files and asks for the output folder to be created.
    pub fn begin(&mut self) -> Option<PrepareJob> {
        if !self.can_start() {
            return None;
        }
        let plan = self.output_plan()?;
        self.summary = None;
        self.error = None;
        let mut row_of = Vec::new();
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.status = match &row.source {
                Source::Rejected(_) => None,
                Source::Media(file) => match skip_reason(self.mode, file.media) {
                    Some(reason) => Some(FileStatus::Skipped(reason.to_string())),
                    None => {
                        row_of.push(index);
                        Some(FileStatus::Queued)
                    }
                },
            };
        }
        self.run_generation += 1;
        self.run = Some(Run {
            row_of,
            output: None,
            cancelling: false,
        });
        Some(PrepareJob {
            generation: self.run_generation,
            plan,
        })
    }

    /// The output folder is ready (or not). Returns what to hand to the engine.
    pub fn prepared(&mut self, generation: u64, folder: Result<PathBuf, String>) -> Option<StartJob> {
        if generation != self.run_generation || self.phase() != Phase::Preparing {
            return None;
        }
        let folder = match folder {
            Ok(folder) => folder,
            Err(message) => {
                self.run = None;
                self.forget_results();
                self.error = Some(message);
                return None;
            }
        };
        let run = self.run.as_mut()?;
        run.output = Some(folder.clone());
        let files = run
            .row_of
            .iter()
            .filter_map(|&i| self.rows[i].media().cloned())
            .collect();
        Some(StartJob {
            generation,
            files,
            settings: Settings {
                mode: self.mode,
                emoji_fit: self.emoji_fit,
                output_dir: folder,
            },
        })
    }

    /// While running, the caller also has to cancel the engine batch.
    pub fn cancel(&mut self) {
        match self.phase() {
            Phase::Preparing => {
                if let Some(run) = self.run.take() {
                    for i in run.row_of {
                        self.rows[i].status = Some(FileStatus::Cancelled);
                    }
                }
                // A late answer for this batch must be ignored.
                self.run_generation += 1;
            }
            Phase::Running => {
                if let Some(run) = self.run.as_mut() {
                    run.cancelling = true;
                }
            }
            Phase::Idle | Phase::Cancelling => {}
        }
    }

    /// Returns the summary when this event ends the current batch.
    pub fn apply(&mut self, generation: u64, event: Event) -> Option<Summary> {
        if generation != self.run_generation {
            return None;
        }
        let run = self.run.as_ref()?;
        match event {
            Event::File { index, status } => {
                if let Some(&row) = run.row_of.get(index) {
                    self.rows[row].status = Some(status);
                }
                None
            }
            Event::Finished => {
                let run = self.run.take()?;
                for &i in &run.row_of {
                    let status = &mut self.rows[i].status;
                    if matches!(status, Some(FileStatus::Queued | FileStatus::Running(_))) {
                        *status = Some(if run.cancelling {
                            FileStatus::Cancelled
                        } else {
                            FileStatus::Failed("файл не был обработан".into())
                        });
                    }
                }
                let summary = self.summarize(run.output.unwrap_or_default(), run.cancelling);
                self.summary = Some(summary.clone());
                Some(summary)
            }
        }
    }

    fn summarize(&self, output: PathBuf, was_cancelled: bool) -> Summary {
        let mut summary = Summary {
            done: 0,
            skipped: 0,
            failed: 0,
            cancelled: 0,
            unreadable: self.counts().rejected,
            bytes: 0,
            sped_up: 0,
            output,
            was_cancelled,
        };
        for row in &self.rows {
            match &row.status {
                Some(FileStatus::Done { bytes, speed, .. }) => {
                    summary.done += 1;
                    summary.bytes += bytes;
                    if *speed > 1.0005 {
                        summary.sped_up += 1;
                    }
                }
                Some(FileStatus::Skipped(_)) => summary.skipped += 1,
                Some(FileStatus::Failed(_)) => summary.failed += 1,
                Some(FileStatus::Cancelled) => summary.cancelled += 1,
                _ => {}
            }
        }
        summary
    }

    /// Progress of the files handed to the engine.
    pub fn progress(&self) -> Option<Progress> {
        let run = self.run.as_ref()?;
        let total = run.row_of.len();
        let mut finished = 0;
        let mut sum = 0.0;
        for &i in &run.row_of {
            match &self.rows[i].status {
                Some(FileStatus::Running(p)) => sum += p.clamp(0.0, 1.0),
                Some(FileStatus::Queued) | None => {}
                Some(_) => {
                    finished += 1;
                    sum += 1.0;
                }
            }
        }
        Some(Progress {
            finished,
            total,
            fraction: if total == 0 { 0.0 } else { sum / total as f32 },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(path: &str, media: MediaKind, seconds: Option<f64>) -> SourceFile {
        SourceFile {
            path: path.into(),
            media,
            width: 640,
            height: 480,
            duration_secs: seconds,
        }
    }
    fn image(path: &str) -> SourceFile {
        media(path, MediaKind::Image, None)
    }
    fn video(path: &str, seconds: f64) -> SourceFile {
        media(path, MediaKind::Animated, Some(seconds))
    }
    fn found(files: Vec<SourceFile>) -> ScanResult {
        ScanResult {
            files,
            rejected: Vec::new(),
        }
    }
    fn dir(path: &str) -> Root {
        Root { path: path.into(), is_dir: true }
    }
    fn file(path: &str) -> Root {
        Root { path: path.into(), is_dir: false }
    }

    fn model_with(files: Vec<SourceFile>) -> Model {
        let mut model = Model::default();
        let job = model.add_inputs(vec!["/src/cats".into()]).unwrap();
        model.scan_done(job.generation, vec![dir("/src/cats")], found(files));
        model
    }

    fn names(model: &Model) -> Vec<&str> {
        model.rows().iter().map(|r| r.name.as_str()).collect()
    }

    fn start(model: &mut Model) -> StartJob {
        let prepare = model.begin().unwrap();
        model.prepared(prepare.generation, Ok("/out".into())).unwrap()
    }

    fn done(bytes: u64, speed: f64) -> FileStatus {
        FileStatus::Done { output: "/out/x".into(), bytes, speed }
    }

    #[test]
    fn adding_again_does_not_duplicate() {
        let mut model = model_with(vec![image("/src/cats/a.png"), video("/src/cats/b.mp4", 2.0)]);
        let job = model.add_inputs(vec!["/src/cats".into()]).unwrap();
        model.scan_done(
            job.generation,
            vec![dir("/src/cats")],
            ScanResult {
                files: vec![image("/src/cats/a.png"), image("/src/cats/c.png"), image("/src/cats/c.png")],
                rejected: vec![("/src/cats/bad.mov".into(), "повреждён".into())],
            },
        );
        assert_eq!(names(&model), ["a.png", "b.mp4", "bad.mov", "c.png"]);
    }

    #[test]
    fn a_removed_file_can_be_added_again() {
        let mut model = model_with(vec![image("/src/cats/a.png"), image("/src/cats/b.png")]);
        model.remove(0);
        assert_eq!(names(&model), ["b.png"]);
        let job = model.add_inputs(vec!["/src/cats/a.png".into()]).unwrap();
        model.scan_done(job.generation, vec![file("/src/cats/a.png")], found(vec![image("/src/cats/a.png")]));
        assert_eq!(names(&model), ["b.png", "a.png"]);
    }

    #[test]
    fn inputs_added_during_a_scan_wait_for_it() {
        let mut model = Model::default();
        let first = model.add_inputs(vec!["/a".into()]).unwrap();
        assert!(model.add_inputs(vec!["/b".into()]).is_none());
        assert!(model.add_inputs(vec!["/c".into()]).is_none());
        let second = model.scan_done(first.generation, vec![], found(vec![])).unwrap();
        assert_eq!(second.inputs, [PathBuf::from("/b"), PathBuf::from("/c")]);
        assert!(model.scanning());
        assert!(model.scan_done(second.generation, vec![], found(vec![])).is_none());
        assert!(!model.scanning());
    }

    #[test]
    fn a_scan_of_a_cleared_list_is_dropped() {
        let mut model = Model::default();
        let old = model.add_inputs(vec!["/old".into()]).unwrap();
        model.clear();
        let new = model.add_inputs(vec!["/new".into()]).unwrap();
        assert_ne!(old.generation, new.generation);
        model.scan_done(old.generation, vec![], found(vec![image("/old/a.png")]));
        assert!(model.rows().is_empty());
        assert!(model.scanning(), "the new scan is still running");
        model.scan_done(new.generation, vec![], found(vec![image("/new/b.png")]));
        assert_eq!(names(&model), ["b.png"]);
    }

    #[test]
    fn unfit_files_are_marked_and_left_out_of_the_batch() {
        let mut model = model_with(vec![
            image("/src/cats/a.png"),
            video("/src/cats/b.mp4", 2.0),
            image("/src/cats/c.png"),
            video("/src/cats/d.gif", 12.6),
        ]);
        let counts = model.counts();
        assert_eq!((counts.ready, counts.unfit, counts.sped_up), (2, 2, 1));
        assert_eq!(model.rows()[0].output(Mode::VideoSticker), None);

        let job = start(&mut model);
        let sent: Vec<_> = job.files.iter().map(|f| f.path.to_str().unwrap()).collect();
        assert_eq!(sent, ["/src/cats/b.mp4", "/src/cats/d.gif"]);
        assert!(matches!(model.rows()[0].status, Some(FileStatus::Skipped(_))));
        assert_eq!(model.rows()[1].status, Some(FileStatus::Queued));
    }

    #[test]
    fn engine_indexes_map_back_to_rows() {
        let mut model = model_with(vec![
            image("/src/cats/a.png"),
            video("/src/cats/b.mp4", 2.0),
            image("/src/cats/c.png"),
            video("/src/cats/d.mp4", 9.0),
        ]);
        let job = start(&mut model);
        model.apply(job.generation, Event::File { index: 1, status: done(100, 3.0) });
        model.apply(job.generation, Event::File { index: 7, status: done(1, 1.0) });
        assert!(matches!(model.rows()[3].status, Some(FileStatus::Done { .. })));
        assert_eq!(model.rows()[1].status, Some(FileStatus::Queued));
        assert!(matches!(model.rows()[2].status, Some(FileStatus::Skipped(_))));
    }

    #[test]
    fn events_of_an_old_batch_are_ignored() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        let old = start(&mut model);
        model.apply(old.generation, Event::Finished);
        let new = start(&mut model);
        model.apply(old.generation, Event::File { index: 0, status: done(5, 1.0) });
        assert!(model.apply(old.generation, Event::Finished).is_none());
        assert_eq!(model.rows()[0].status, Some(FileStatus::Queued));
        assert_eq!(model.phase(), Phase::Running);
        assert!(model.apply(new.generation, Event::Finished).is_some());
        assert_eq!(model.phase(), Phase::Idle);
    }

    #[test]
    fn a_folder_that_arrives_after_cancel_is_ignored() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        let prepare = model.begin().unwrap();
        model.cancel();
        assert_eq!(model.phase(), Phase::Idle);
        assert!(model.prepared(prepare.generation, Ok("/out".into())).is_none());
        assert_eq!(model.rows()[0].status, Some(FileStatus::Cancelled));
    }

    #[test]
    fn an_unwritable_folder_stops_the_batch_with_a_message() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        let prepare = model.begin().unwrap();
        assert!(model.prepared(prepare.generation, Err("нет прав".into())).is_none());
        assert_eq!(model.phase(), Phase::Idle);
        assert_eq!(model.error(), Some("нет прав"));
        assert_eq!(model.rows()[0].status, None);
    }

    #[test]
    fn the_list_and_settings_are_locked_during_a_batch() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        start(&mut model);
        model.set_mode(Mode::Emoji);
        model.set_emoji_fit(EmojiFit::Crop);
        model.set_custom_output(Some("/elsewhere".into()));
        model.remove(0);
        model.clear();
        assert!(model.add_inputs(vec!["/more".into()]).is_none());
        assert!(model.begin().is_none());
        assert_eq!(model.mode(), Mode::VideoSticker);
        assert_eq!(model.emoji_fit(), EmojiFit::Pad);
        assert_eq!(model.custom_output(), None);
        assert_eq!(model.rows().len(), 1);
    }

    #[test]
    fn start_waits_for_the_scan() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        model.add_inputs(vec!["/more".into()]);
        assert!(!model.can_start());
        assert!(model.begin().is_none());
    }

    #[test]
    fn progress_and_totals() {
        let mut model = model_with(vec![
            video("/src/cats/a.mp4", 1.0),
            video("/src/cats/b.mp4", 6.0),
            video("/src/cats/c.mp4", 1.0),
            video("/src/cats/d.mp4", 1.0),
            image("/src/cats/e.png"),
        ]);
        let job = start(&mut model);
        let gen = job.generation;
        model.apply(gen, Event::File { index: 0, status: done(1000, 1.0) });
        model.apply(gen, Event::File { index: 1, status: FileStatus::Running(0.5) });
        let progress = model.progress().unwrap();
        assert_eq!((progress.finished, progress.total), (1, 4));
        assert!((progress.fraction - 0.375).abs() < 1e-6);

        model.apply(gen, Event::File { index: 1, status: done(500, 2.0) });
        model.apply(gen, Event::File { index: 2, status: FileStatus::Failed("сбой".into()) });
        model.cancel();
        assert_eq!(model.phase(), Phase::Cancelling);
        let summary = model.apply(gen, Event::Finished).unwrap();
        assert_eq!(
            (summary.done, summary.skipped, summary.failed, summary.cancelled),
            (2, 1, 1, 1)
        );
        assert_eq!((summary.bytes, summary.sped_up), (1500, 1));
        assert!(summary.was_cancelled);
        assert_eq!(summary.output, PathBuf::from("/out"));
    }

    #[test]
    fn unreported_files_fail_when_the_engine_finishes() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        let job = start(&mut model);
        let summary = model.apply(job.generation, Event::Finished).unwrap();
        assert_eq!(summary.failed, 1);
    }

    #[test]
    fn speedup_is_reported_only_for_video_results() {
        let model = model_with(vec![video("/src/cats/a.mp4", 12.6), video("/src/cats/b.mp4", 3.0)]);
        assert!((model.rows()[0].speedup(Mode::VideoSticker).unwrap() - 4.2).abs() < 1e-9);
        assert!(model.rows()[0].speedup(Mode::Emoji).is_some());
        assert_eq!(model.rows()[0].speedup(Mode::StaticSticker), None);
        assert_eq!(model.rows()[1].speedup(Mode::VideoSticker), None);
    }

    #[test]
    fn output_folder_next_to_a_dropped_folder() {
        let mut model = model_with(vec![video("/src/cats/sub/a.mp4", 1.0)]);
        assert_eq!(
            model.output_plan(),
            Some(OutputPlan::Auto { parent: "/src".into(), name: "cats_стикеры".into() })
        );
        model.set_mode(Mode::Emoji);
        assert_eq!(
            model.output_plan(),
            Some(OutputPlan::Auto { parent: "/src".into(), name: "cats_эмодзи".into() })
        );
    }

    #[test]
    fn output_folder_next_to_dropped_files() {
        let mut model = Model::default();
        let job = model.add_inputs(vec!["/pics/dog.gif".into()]).unwrap();
        model.scan_done(job.generation, vec![file("/pics/dog.gif")], found(vec![video("/pics/dog.gif", 1.0)]));
        assert_eq!(
            model.output_plan(),
            Some(OutputPlan::Auto { parent: "/pics".into(), name: "dog_стикеры".into() })
        );
        let job = model.add_inputs(vec!["/pics/cat.gif".into()]).unwrap();
        model.scan_done(job.generation, vec![file("/pics/cat.gif")], found(vec![video("/pics/cat.gif", 1.0)]));
        assert_eq!(
            model.output_plan(),
            Some(OutputPlan::Auto { parent: "/pics".into(), name: "pics_стикеры".into() })
        );
    }

    #[test]
    fn a_chosen_folder_wins() {
        let mut model = model_with(vec![video("/src/cats/a.mp4", 1.0)]);
        model.set_custom_output(Some("/chosen".into()));
        assert_eq!(model.output_plan(), Some(OutputPlan::Custom("/chosen".into())));
        model.set_custom_output(None);
        assert!(matches!(model.output_plan(), Some(OutputPlan::Auto { .. })));
    }

    #[test]
    fn taken_names_get_a_number() {
        let taken = [PathBuf::from("/p/a_стикеры"), PathBuf::from("/p/a_стикеры 2")];
        let free = free_name(Path::new("/p"), "a_стикеры", |p| taken.iter().any(|t| t == p));
        assert_eq!(free, PathBuf::from("/p/a_стикеры 3"));
        assert_eq!(free_name(Path::new("/p"), "b", |_| false), PathBuf::from("/p/b"));
    }
}
