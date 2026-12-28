//! Connects the model, the background tasks and the drawing.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;
use sticker_core::{Event, Tools};
use sticker_engine::Batch;

use crate::demo::Flags;
use crate::state::{Model, OutputPlan};
use crate::tasks::{self, Bus, Msg, Pick};
use crate::theme;
use crate::ui::{self, Action, View};
use crate::update::Updater;

/// How long closing the window waits for the engine to stop ffmpeg.
const EXIT_TIMEOUT: Duration = Duration::from_secs(3);

pub struct App {
    model: Model,
    tools: Result<Tools, String>,
    bus: Bus,
    inbox: Receiver<Msg>,
    batch: Option<Batch>,
    /// The batch writes into a folder we created ourselves.
    own_folder: bool,
    dialog_open: bool,
    /// The folder the next batch would use, for the plan it was computed from.
    planned: Option<(OutputPlan, PathBuf)>,
    probing: Option<OutputPlan>,
    home: Option<PathBuf>,
    flags: Flags,
    updater: Updater,
    /// An update is ready to be put in place.
    quit: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut flags: Flags) -> Self {
        theme::install(&cc.egui_ctx);
        let (sender, inbox) = channel();
        let mut model = Model::default();
        let tools = if flags.demo.is_some() {
            Ok(Tools {
                ffmpeg: PathBuf::new(),
                ffprobe: PathBuf::new(),
            })
        } else {
            Tools::locate()
        };
        flags.apply(&mut model);
        let inputs = std::mem::take(&mut flags.add);
        let mut updater = Updater::new(&cc.egui_ctx);
        updater.start(flags.demo.is_some());
        let mut app = Self {
            model,
            tools,
            bus: Bus::new(sender, cc.egui_ctx.clone()),
            inbox,
            batch: None,
            own_folder: false,
            dialog_open: false,
            planned: None,
            probing: None,
            // `~` means the home folder only on macOS; Windows shows full paths.
            home: std::env::var_os("HOME")
                .filter(|_| !cfg!(windows))
                .map(PathBuf::from),
            flags,
            updater,
            quit: false,
        };
        if !inputs.is_empty() {
            app.add(inputs);
        }
        app
    }

    fn add(&mut self, inputs: Vec<PathBuf>) {
        let Ok(tools) = &self.tools else {
            return;
        };
        if let Some(job) = self.model.add_inputs(inputs) {
            tasks::scan(self.bus.clone(), tools.clone(), job);
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Scanned {
                generation,
                roots,
                result,
            } => {
                let next = self.model.scan_done(generation, roots, result);
                if let (Some(job), Ok(tools)) = (next, &self.tools) {
                    tasks::scan(self.bus.clone(), tools.clone(), job);
                }
            }
            Msg::ScanFailed { generation } => {
                let next = self.model.scan_failed(generation);
                if let (Some(job), Ok(tools)) = (next, &self.tools) {
                    tasks::scan(self.bus.clone(), tools.clone(), job);
                }
            }
            Msg::PickedInputs(inputs) => {
                self.dialog_open = false;
                self.add(inputs);
            }
            Msg::PickedOutput(folder) => {
                self.dialog_open = false;
                if folder.is_some() {
                    self.model.set_custom_output(folder);
                }
            }
            Msg::Probed { plan, folder } => {
                self.probing = None;
                self.planned = Some((plan, folder));
            }
            Msg::Prepared { generation, folder } => {
                let created = folder.as_ref().ok().cloned();
                let own = self.model.custom_output().is_none();
                match (self.model.prepared(generation, folder), &self.tools) {
                    (Some(job), Ok(tools)) => {
                        self.own_folder = own;
                        self.batch = Some(tasks::convert(self.bus.clone(), tools.clone(), job));
                    }
                    // Cancelled while the folder was being made.
                    _ => {
                        if let (Some(folder), true) = (created, own) {
                            tasks::remove_if_empty(folder);
                        }
                    }
                }
                self.planned = None;
            }
            Msg::Engine { generation, event } => {
                if let Some(summary) = self.model.apply(generation, event) {
                    self.batch = None;
                    self.planned = None;
                    if summary.done == 0 && self.own_folder {
                        tasks::remove_if_empty(summary.output);
                    }
                }
            }
        }
    }

    fn perform(&mut self, action: Action, frame: &eframe::Frame) {
        let demo = self.flags.demo.is_some();
        match action {
            Action::PickFolders => self.pick(frame, Pick::InputFolders),
            Action::PickFiles => self.pick(frame, Pick::InputFiles),
            Action::PickOutput => self.pick(frame, Pick::OutputFolder),
            Action::ResetOutput => self.model.set_custom_output(None),
            Action::SetMode(mode) => self.model.set_mode(mode),
            Action::SetFit(fit) => self.model.set_emoji_fit(fit),
            Action::Remove(index) => self.model.remove(index),
            Action::Clear => self.model.clear(),
            // The files of a demo do not exist, so there is nothing to convert.
            Action::Start if demo => {}
            // The window is closing for an update.
            Action::Start if self.updater.quitting() => {}
            Action::Start => self.start(),
            Action::Cancel => {
                self.model.cancel();
                if let Some(batch) = &self.batch {
                    batch.cancel();
                }
            }
            Action::OpenFolder(folder) => tasks::open_folder(folder),
            Action::Update(command) => {
                if self.updater.perform(command, self.model.locked()) {
                    self.quit = true;
                }
            }
        }
    }

    fn start(&mut self) {
        if let Some(job) = self.model.begin() {
            tasks::prepare_output(self.bus.clone(), job);
        }
    }

    fn pick(&mut self, frame: &eframe::Frame, what: Pick) {
        if !self.dialog_open && !self.model.locked() {
            self.dialog_open = true;
            tasks::pick(self.bus.clone(), frame, what);
        }
    }

    /// Asks for the real folder name whenever the plan changes.
    fn refresh_output(&mut self) {
        if self.model.locked() {
            return;
        }
        let Some(plan) = self.model.output_plan() else {
            return;
        };
        let known = self.planned.as_ref().is_some_and(|(p, _)| *p == plan);
        if !known && self.probing.is_none() {
            self.probing = Some(plan.clone());
            tasks::probe_output(self.bus.clone(), plan);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        theme::keep_title_bar_dark(ctx);
        while let Ok(msg) = self.inbox.try_recv() {
            self.handle(msg);
        }
        self.refresh_output();
        let restart = self.updater.poll(self.model.locked());
        if restart || std::mem::take(&mut self.quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // `--run`: the same as pressing the button once the files are read.
        if self.flags.run && self.model.can_start() {
            self.flags.run = false;
            self.start();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let (dropped, hovering) = ui.input(|i| {
            let dropped: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect();
            (dropped, !i.raw.hovered_files.is_empty())
        });
        if !dropped.is_empty() {
            self.add(dropped);
        }

        let output_folder = self.model.running_output().map(PathBuf::from).or_else(|| {
            let plan = self.model.output_plan()?;
            let (known, folder) = self.planned.as_ref()?;
            (*known == plan).then(|| folder.clone())
        });
        let view = View {
            model: &self.model,
            tools_error: self.tools.as_ref().err().map(String::as_str),
            output_folder: output_folder.as_deref(),
            home: self.home.as_deref(),
            dialog_open: self.dialog_open,
            dragging: hovering || self.flags.shows_drag(),
            updater: &self.updater,
        };
        let mut actions = Vec::new();
        ui::draw(ui, &view, &mut actions);
        self.updater.frame_drawn();

        if !actions.is_empty() {
            for action in actions {
                self.perform(action, frame);
            }
            self.refresh_output();
            ui.ctx().request_repaint();
        }
        #[cfg(debug_assertions)]
        {
            self.flags.close_when_due(ui.ctx());
            // With `--add`, wait until the work is over before taking the picture.
            let busy = self.model.scanning() || self.model.locked() || self.flags.run;
            if !busy {
                self.flags.take_screenshot(ui.ctx());
            }
        }
    }

    /// Runs both on closing the window and on Cmd+Q or Alt+F4.
    fn on_exit(&mut self) {
        self.updater.shutdown();
        let Some(batch) = self.batch.take() else {
            return;
        };
        let folder = self.model.running_output().map(PathBuf::from);
        batch.cancel();
        // Give the engine time to kill ffmpeg before the process goes away.
        let deadline = Instant::now() + EXIT_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.inbox.recv_timeout(left) {
                Ok(Msg::Engine {
                    event: Event::Finished,
                    ..
                })
                | Err(_) => break,
                Ok(_) => {}
            }
        }
        if let (Some(folder), true) = (folder, self.own_folder) {
            tasks::remove_empty_folder(&folder);
        }
    }
}
