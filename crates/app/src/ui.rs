//! Drawing. Reads the model and reports what the user asked for; changes nothing itself.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, LayerId, Layout, Order,
    Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, TextWrapMode, Ui,
    UiBuilder, WidgetInfo,
};
use eframe::egui::text::{LayoutJob, TextFormat};
use sticker_core::{EmojiFit, FileStatus, Mode};

use crate::format;
use crate::state::{skip_reason, Model, Phase, Row, Source, STRONG_SPEEDUP};
use crate::theme::{self, strong, Palette, GAP, RADIUS};
use crate::update::{self, Updater};

pub const ROW_HEIGHT: f32 = 48.0;

pub enum Action {
    PickFolders,
    PickFiles,
    PickOutput,
    ResetOutput,
    SetMode(Mode),
    SetFit(EmojiFit),
    Remove(usize),
    Clear,
    Start,
    Cancel,
    OpenFolder(PathBuf),
    Update(update::Command),
}

pub struct View<'a> {
    pub model: &'a Model,
    /// ffmpeg could not be found.
    pub tools_error: Option<&'a str>,
    /// Where the next batch will go.
    pub output_folder: Option<&'a Path>,
    pub home: Option<&'a Path>,
    pub dialog_open: bool,
    /// Something is being dragged over the window.
    pub dragging: bool,
    pub updater: &'a Updater,
}

impl View<'_> {
    fn can_add(&self) -> bool {
        !self.model.locked() && self.tools_error.is_none() && !self.dialog_open
    }
}

pub fn draw(ui: &mut Ui, view: &View, actions: &mut Vec<Action>) {
    let p = theme::PALETTE;
    let bar = egui::Frame::new()
        .fill(p.surface)
        .inner_margin(egui::Margin::symmetric(16, 12));
    // Panels added first lie outermost: the strip on top, the version line at the bottom.
    let mut commands = Vec::new();
    update::strip(ui, view.updater, view.model.locked(), p, &mut commands);
    update::footer(ui, view.updater, p, &mut commands);
    actions.extend(commands.into_iter().map(Action::Update));
    egui::Panel::bottom("actions")
        .frame(bar)
        .show(ui, |ui| action_bar(ui, view, p, actions));

    let body = egui::Frame::new().fill(p.background).inner_margin(16);
    egui::CentralPanel::default().frame(body).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        if let Some(message) = view.tools_error {
            banner(ui, p, message);
        }
        modes(ui, view, p, actions);
        if view.model.rows().is_empty() {
            empty_drop_area(ui, view, p, actions);
        } else {
            drop_strip(ui, view, p, actions);
            output_row(ui, view, p, actions);
            list(ui, view, p, actions);
        }
    });

    if view.dragging {
        drag_overlay(ui.ctx(), view, p);
    }
}

fn banner(ui: &mut Ui, p: Palette, message: &str) {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.5, p.danger))
        .corner_radius(RADIUS)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(message).color(p.danger));
        });
}

fn modes(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let cards = [
        (Mode::VideoSticker, "Видеостикеры", "Видео и GIF → WEBM, до 3 с"),
        (Mode::StaticSticker, "Статичные", "Любые файлы → PNG 512 px"),
        (Mode::Emoji, "Эмодзи", "Квадрат 100×100 px"),
    ];
    let locked = view.model.locked();
    ui.add_enabled_ui(!locked, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let width = (ui.available_width() - 16.0) / 3.0;
        ui.horizontal(|ui| {
            for (mode, title, hint) in cards {
                let selected = view.model.mode() == mode;
                let (rect, response) = ui.allocate_exact_size(vec2(width, 58.0), Sense::click());
                response.widget_info(|| {
                    WidgetInfo::selected(egui::Role::RadioButton, !locked, selected, title)
                });
                let fill = if selected {
                    p.accent_soft
                } else if response.hovered() && !locked {
                    p.hover
                } else {
                    p.surface
                };
                let outline = if selected || response.has_focus() {
                    Stroke::new(1.5, p.accent)
                } else {
                    Stroke::new(1.0, p.border)
                };
                ui.painter()
                    .rect(rect, RADIUS, fill, outline, StrokeKind::Inside);
                let text_width = rect.width() - 24.0;
                let title_color = if selected { p.accent } else { p.text };
                paint_line(
                    ui,
                    rect.min + vec2(12.0, 10.0),
                    text_width,
                    strong(title, 14.0).color(title_color),
                );
                paint_line(
                    ui,
                    rect.min + vec2(12.0, 33.0),
                    text_width,
                    RichText::new(hint).size(12.0).color(p.muted),
                );
                if response.clicked() {
                    actions.push(Action::SetMode(mode));
                }
            }
        });
        if view.model.mode() == Mode::Emoji {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Неквадратные картинки:").color(p.muted));
                for (fit, label) in [
                    (EmojiFit::Pad, "Вписать целиком"),
                    (EmojiFit::Crop, "Обрезать по центру"),
                ] {
                    let selected = view.model.emoji_fit() == fit;
                    let button = egui::Button::selectable(selected, label).frame_when_inactive(true);
                    if ui.add(button).clicked() {
                        actions.push(Action::SetFit(fit));
                    }
                }
            });
        }
    });
}

fn add_buttons(ui: &mut Ui, view: &View, actions: &mut Vec<Action>, rects: [Rect; 2]) {
    ui.add_enabled_ui(view.can_add(), |ui| {
        if ui.put(rects[0], egui::Button::new("Выбрать папку")).clicked() {
            actions.push(Action::PickFolders);
        }
        if ui.put(rects[1], egui::Button::new("Выбрать файлы")).clicked() {
            actions.push(Action::PickFiles);
        }
    });
}

fn empty_drop_area(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let size = vec2(ui.available_width(), ui.available_height().max(180.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    dashed_box(ui.painter(), rect, p.surface, Stroke::new(1.5, p.border));

    let center = rect.center();
    let painter = ui.painter();
    plus_mark(painter, center - vec2(0.0, 76.0), p);
    let title = if view.model.scanning() {
        "Читаю файлы…"
    } else {
        "Перетащите сюда папку или файлы"
    };
    paint_centered(ui, center - vec2(0.0, 30.0), strong(title, 18.0).color(p.text));
    paint_centered(
        ui,
        center - vec2(0.0, 4.0),
        RichText::new("Картинки, GIF и видео. Папки просматриваются целиком.")
            .size(13.0)
            .color(p.muted),
    );
    if view.model.scanning() {
        let spot = Rect::from_center_size(center + vec2(0.0, 34.0), vec2(22.0, 22.0));
        ui.put(spot, egui::Spinner::new().color(p.accent));
    } else {
        let size = vec2(150.0, 32.0);
        let left = Rect::from_min_size(center + vec2(-size.x - 5.0, 20.0), size);
        let right = left.translate(vec2(size.x + 10.0, 0.0));
        add_buttons(ui, view, actions, [left, right]);
    }
}

fn drop_strip(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    dashed_box(ui.painter(), rect, p.surface, Stroke::new(1.0, p.border));

    let size = vec2(132.0, 30.0);
    let right = Rect::from_min_size(pos2(rect.right() - 12.0 - size.x, rect.center().y - 15.0), size);
    let left = right.translate(vec2(-size.x - 8.0, 0.0));

    let mut x = rect.left() + 16.0;
    let text = if view.model.scanning() {
        let spot = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0));
        ui.put(spot, egui::Spinner::new().color(p.accent));
        x += 26.0;
        "Читаю файлы…"
    } else if view.model.locked() {
        "Список заблокирован до конца конвертации"
    } else {
        "Перетащите ещё папки или файлы"
    };
    paint_line(
        ui,
        pos2(x, rect.center().y - 9.0),
        left.left() - x - 8.0,
        RichText::new(text).color(p.muted),
    );
    add_buttons(ui, view, actions, [left, right]);
}

fn output_row(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let locked = view.model.locked();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Сохранить в").color(p.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(!locked && !view.dialog_open, |ui| {
                if ui.button("Изменить…").clicked() {
                    actions.push(Action::PickOutput);
                }
                if view.model.custom_output().is_some() && ui.button("По умолчанию").clicked() {
                    actions.push(Action::ResetOutput);
                }
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let Some(folder) = view.output_folder else {
                    return;
                };
                let max_chars = (ui.available_width() / 7.5) as usize;
                let shown = format::middle_ellipsis(&format::short_path(folder, view.home), max_chars);
                ui.add(egui::Label::new(shown).truncate())
                    .on_hover_text(folder.display().to_string());
            });
        });
    });
}

fn list(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let counts = view.model.counts();
    let locked = view.model.locked();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(!locked, |ui| {
                if ui.button("Очистить").clicked() {
                    actions.push(Action::Clear);
                }
            });
            // The notes wrap instead of running under the button in a narrow window.
            let notes_layout = Layout::left_to_right(Align::Center).with_main_wrap(true);
            ui.with_layout(notes_layout, |ui| {
                ui.label(strong(format::count(counts.total, "файл", "файла", "файлов"), 14.0));
                let mut notes = Vec::new();
                if counts.unfit > 0 {
                    let verb = format::plural(counts.unfit, "не подходит", "не подходят", "не подходят");
                    notes.push((format!("{} {verb} режиму", counts.unfit), p.warn));
                }
                if counts.rejected > 0 {
                    let verb = format::plural(counts.rejected, "не читается", "не читаются", "не читаются");
                    notes.push((format!("{} {verb}", counts.rejected), p.danger));
                }
                if counts.sped_up > 0 {
                    let color = if counts.strongly_sped_up > 0 { p.danger } else { p.warn };
                    let verb = format::plural(counts.sped_up, "ускорится", "ускорятся", "ускорятся");
                    let mut text = format!("{} {verb}", counts.sped_up);
                    if counts.strongly_sped_up > 0 {
                        text += &format!(" (сильно: {})", counts.strongly_sped_up);
                    }
                    notes.push((text, color));
                }
                for (text, color) in notes {
                    ui.label(RichText::new(text).size(12.0).color(color));
                }
            });
        });
    });

    let rows = view.model.rows();
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(RADIUS)
        .inner_margin(1)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    for index in range {
                        row(ui, view, p, index, &rows[index], actions);
                    }
                });
        });
}

/// The status word on the right of a row.
fn status_label(row: &Row, mode: Mode, p: Palette) -> Option<(String, Color32)> {
    let text = |t: &str, c| Some((t.to_string(), c));
    if matches!(row.source, Source::Rejected(_)) {
        return text("Не читается", p.danger);
    }
    match &row.status {
        None if row.output(mode).is_none() => text("Будет пропущен", p.warn),
        None => None,
        Some(FileStatus::Queued) => text("В очереди", p.muted),
        Some(FileStatus::Running(progress)) => {
            Some((format!("{:.0} %", progress.clamp(0.0, 1.0) * 100.0), p.accent))
        }
        Some(FileStatus::Done { bytes, .. }) => {
            Some((format!("Готово · {}", format::bytes(*bytes)), p.success))
        }
        Some(FileStatus::Skipped(_)) => text("Пропущен", p.warn),
        Some(FileStatus::Failed(_)) => text("Ошибка", p.danger),
        Some(FileStatus::Cancelled) => text("Отменено", p.muted),
    }
}

/// Second line of a row: coloured pieces joined with dots.
fn details(row: &Row, mode: Mode, p: Palette) -> Vec<(String, Color32)> {
    let file = match &row.source {
        Source::Rejected(reason) => return vec![(reason.clone(), p.danger)],
        Source::Media(file) => file,
    };
    if let Some(FileStatus::Failed(reason)) = &row.status {
        return vec![(reason.clone(), p.danger)];
    }
    let mut parts = Vec::new();
    // The speed-up comes first so a narrow window cannot cut it off.
    let speedup = match &row.status {
        Some(FileStatus::Done { speed, .. }) => (*speed > 1.0005).then_some((*speed, "ускорено")),
        Some(FileStatus::Skipped(_) | FileStatus::Cancelled) => None,
        _ => row.speedup(mode).map(|factor| (factor, "ускорится")),
    };
    if let Some((factor, verb)) = speedup {
        parts.push(if factor >= STRONG_SPEEDUP {
            (format!("сильно {verb} {}", format::speed(factor)), p.danger)
        } else {
            (format!("{verb} {}", format::speed(factor)), p.warn)
        });
    }
    let mut meta = Vec::new();
    if !row.extension.is_empty() {
        meta.push(row.extension.clone());
    }
    if file.width > 0 && file.height > 0 {
        meta.push(format!("{}×{}", file.width, file.height));
    }
    if let Some(seconds) = file.duration_secs {
        meta.push(format::duration(seconds));
    }
    parts.push((meta.join(" · "), p.muted));
    let reason = match &row.status {
        Some(FileStatus::Skipped(reason)) => Some(reason.as_str()),
        None => skip_reason(mode, file.media),
        _ => None,
    };
    if let Some(reason) = reason {
        parts.push((reason.to_string(), p.muted));
    }
    parts
}

fn row(ui: &mut Ui, view: &View, p: Palette, index: usize, row: &Row, actions: &mut Vec<Action>) {
    let mode = view.model.mode();
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    if index > 0 {
        ui.painter()
            .hline(rect.x_range().shrink(12.0), rect.top(), Stroke::new(1.0, p.border));
    }

    let remove = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(26.0, 26.0));
    let status = status_label(row, mode, p);
    let status_width = status.map_or(0.0, |(text, color)| {
        let galley = ui.painter().layout_no_wrap(text, FontId::proportional(13.0), color);
        let width = galley.size().x;
        let pos = pos2(remove.left() - 10.0 - width, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, color);
        width + 16.0
    });
    let left = rect.left() + 12.0;
    let width = remove.left() - 10.0 - status_width - left;

    paint_line(ui, pos2(left, rect.top() + 7.0), width, RichText::new(&row.name).color(p.text));

    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let parts = details(row, mode, p);
    for (i, (text, color)) in parts.iter().enumerate() {
        let format = |color| TextFormat::simple(FontId::proportional(12.0), color);
        if i > 0 {
            job.append(" · ", 0.0, format(p.muted));
        }
        job.append(text, 0.0, format(*color));
    }
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(left, rect.top() + 27.0), galley, p.muted);

    if let Some(FileStatus::Running(progress)) = &row.status {
        let track = Rect::from_min_max(
            pos2(left, rect.bottom() - 4.0),
            pos2(rect.right() - 12.0, rect.bottom() - 1.0),
        );
        bar(ui, track, *progress, p);
    }

    let over_row = response.contains_pointer();
    response.on_hover_ui_at_pointer(|ui| {
        ui.set_max_width(420.0);
        ui.label(row.path.display().to_string());
        for (text, color) in &parts {
            ui.label(RichText::new(text).size(12.0).color(*color));
        }
    });

    if view.model.locked() {
        return;
    }
    let button = ui.interact(remove, Id::unique(("remove", &row.path)), Sense::click());
    button.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, true, format!("Убрать {}", row.name))
    });
    if button.hovered() || button.has_focus() {
        ui.painter().rect_filled(remove, 6.0, p.hover);
    }
    let color = if button.hovered() {
        p.danger
    } else if over_row {
        p.text
    } else {
        p.muted
    };
    let arm = 4.5;
    let c = remove.center();
    let stroke = Stroke::new(1.5, color);
    ui.painter()
        .line_segment([c + vec2(-arm, -arm), c + vec2(arm, arm)], stroke);
    ui.painter()
        .line_segment([c + vec2(arm, -arm), c + vec2(-arm, arm)], stroke);
    if button.on_hover_text("Убрать из списка").clicked() {
        actions.push(Action::Remove(index));
    }
}

fn bar(ui: &Ui, track: Rect, fraction: f32, p: Palette) {
    let radius = CornerRadius::same((track.height() / 2.0) as u8);
    ui.painter().rect_filled(track, radius, p.border);
    let width = track.width() * fraction.clamp(0.0, 1.0);
    if width > 0.0 {
        let done = Rect::from_min_size(track.min, vec2(width.max(track.height()), track.height()));
        ui.painter().rect_filled(done, radius, p.accent);
    }
}

fn primary_button(ui: &mut Ui, p: Palette, label: &str, enabled: bool) -> Response {
    // Dark text on a dimmed green would vanish, so the disabled button is grey.
    let (text, fill) = if enabled {
        (p.on_accent, p.accent_fill)
    } else {
        (p.text, p.border)
    };
    let button = egui::Button::new(strong(label, 14.0).color(text))
        .fill(fill)
        .stroke(Stroke::NONE)
        .min_size(vec2(160.0, 36.0));
    ui.add_enabled(enabled, button)
}

fn secondary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    ui.add_enabled(enabled, egui::Button::new(label).min_size(vec2(120.0, 36.0)))
}

fn action_bar(ui: &mut Ui, view: &View, p: Palette, actions: &mut Vec<Action>) {
    let model = view.model;
    if let Some(error) = model.error() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(error).color(p.danger));
            if !model.rows().is_empty() && ui.button("Выбрать другую папку").clicked() {
                actions.push(Action::PickOutput);
            }
        });
        ui.add_space(6.0);
    }

    let size = vec2(ui.available_width(), 40.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(40.0);
        let phase = model.phase();
        if phase != Phase::Idle {
            if secondary_button(ui, "Отмена", phase != Phase::Cancelling).clicked() {
                actions.push(Action::Cancel);
            }
            ui.add_space(8.0);
            running_status(ui, model, p);
            return;
        }

        let can_start = model.can_start() && view.tools_error.is_none();
        if let Some(summary) = model.summary() {
            if summary.done > 0 {
                if primary_button(ui, p, "Открыть папку", true).clicked() {
                    actions.push(Action::OpenFolder(summary.output.clone()));
                }
                if secondary_button(ui, "Сделать заново", can_start).clicked() {
                    actions.push(Action::Start);
                }
            } else if primary_button(ui, p, "Сделать стикеры", can_start).clicked() {
                actions.push(Action::Start);
            }
        } else if primary_button(ui, p, "Сделать стикеры", can_start).clicked() {
            actions.push(Action::Start);
        }

        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            match model.summary() {
                Some(summary) => summary_text(ui, summary, p),
                None => idle_text(ui, view, p),
            }
        });
    });
}

fn running_status(ui: &mut Ui, model: &Model, p: Palette) {
    let Some(progress) = model.progress() else {
        return;
    };
    let text = match model.phase() {
        Phase::Preparing => "Готовлю папку…".to_string(),
        Phase::Cancelling => "Отменяю…".to_string(),
        _ => format!("Готово {} из {}", progress.finished, progress.total),
    };
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(4.0);
        ui.label(strong(text, 14.0));
        let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        bar(ui, track, progress.fraction, p);
    });
}

fn idle_text(ui: &mut Ui, view: &View, p: Palette) {
    let counts = view.model.counts();
    let text = if counts.total == 0 {
        "Добавьте картинки или видео".to_string()
    } else if view.model.scanning() {
        "Читаю файлы…".to_string()
    } else if counts.ready == 0 {
        "Для этого режима нет подходящих файлов".to_string()
    } else {
        format!(
            "К конвертации: {} из {}",
            counts.ready,
            format::count(counts.total, "файла", "файлов", "файлов")
        )
    };
    ui.add_space(11.0);
    ui.add(egui::Label::new(RichText::new(text).color(p.muted)).truncate());
}

fn summary_text(ui: &mut Ui, summary: &crate::state::Summary, p: Palette) {
    let files = format::count(summary.done, "файл", "файла", "файлов");
    let title = match (summary.was_cancelled, summary.done) {
        (true, _) => format!("Отменено. Готово: {files}"),
        (false, 0) => "Не получилось сделать ни одного файла".to_string(),
        (false, _) => format!("Готово: {files}, {}", format::bytes(summary.bytes)),
    };
    let mut notes = Vec::new();
    for (value, label) in [
        (summary.failed, "с ошибкой"),
        (summary.skipped, "пропущено"),
        (summary.unreadable, "не читается"),
        (summary.cancelled, "отменено"),
        (summary.sped_up, "ускорено"),
    ] {
        if value > 0 {
            notes.push(format!("{label}: {value}"));
        }
    }
    if summary.done > 0 {
        if let Some(name) = summary.output.file_name() {
            notes.push(format!("папка «{}»", name.to_string_lossy()));
        }
    }
    let color = if summary.done == 0 && !summary.was_cancelled {
        p.danger
    } else {
        p.text
    };
    ui.add(egui::Label::new(strong(title, 14.0).color(color)).truncate());
    ui.add(egui::Label::new(RichText::new(notes.join(" · ")).size(12.0).color(p.muted)).wrap());
}

fn drag_overlay(ctx: &egui::Context, view: &View, p: Palette) {
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("drag")));
    let screen = ctx.content_rect();
    painter.rect_filled(screen, 0.0, p.background.gamma_multiply(0.92));
    let accepted = view.can_add();
    let color = if accepted { p.accent } else { p.muted };
    let area = screen.shrink(14.0);
    let fill = if accepted { p.accent_soft } else { p.surface };
    dashed_box(&painter, area, fill, Stroke::new(2.5, color));
    if accepted {
        plus_mark(&painter, area.center() - vec2(0.0, 40.0), p);
    }
    let text = if accepted {
        "Отпустите, чтобы добавить"
    } else if view.model.locked() {
        "Идёт конвертация — добавить можно после неё"
    } else {
        "Сейчас добавить нельзя"
    };
    painter.text(
        area.center() + vec2(0.0, 8.0),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(20.0),
        p.text,
    );
}

fn plus_mark(painter: &egui::Painter, center: egui::Pos2, p: Palette) {
    painter.circle_filled(center, 22.0, p.accent_fill);
    let stroke = Stroke::new(3.0, p.on_accent);
    painter.line_segment([center - vec2(9.0, 0.0), center + vec2(9.0, 0.0)], stroke);
    painter.line_segment([center - vec2(0.0, 9.0), center + vec2(0.0, 9.0)], stroke);
}

fn dashed_box(painter: &egui::Painter, rect: Rect, fill: Color32, stroke: Stroke) {
    painter.rect_filled(rect, RADIUS, fill);
    let inner = rect.shrink(stroke.width / 2.0);
    let r = f32::from(RADIUS);
    let (l, t, right, b) = (inner.left(), inner.top(), inner.right(), inner.bottom());
    // Straight sides, then corners drawn as short arcs so they stay rounded.
    for side in [
        [pos2(l + r, t), pos2(right - r, t)],
        [pos2(right, t + r), pos2(right, b - r)],
        [pos2(right - r, b), pos2(l + r, b)],
        [pos2(l, b - r), pos2(l, t + r)],
    ] {
        painter.extend(Shape::dashed_line(&side, stroke, 7.0, 5.0));
    }
    for (center, from) in [
        (pos2(l + r, t + r), 180.0_f32),
        (pos2(right - r, t + r), 270.0),
        (pos2(right - r, b - r), 0.0),
        (pos2(l + r, b - r), 90.0),
    ] {
        let arc = (0..=6)
            .map(|i| {
                let angle = (from + 15.0 * i as f32).to_radians();
                center + r * vec2(angle.cos(), angle.sin())
            })
            .collect();
        painter.add(Shape::line(arc, stroke));
    }
}

/// One line of text at `pos`, cut with "…" at `width`.
fn paint_line(ui: &Ui, pos: egui::Pos2, width: f32, text: RichText) {
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        width.max(0.0),
        TextStyle::Body,
    );
    ui.painter().galley(pos, galley, ui.visuals().text_color());
}

fn paint_centered(ui: &mut Ui, center: egui::Pos2, text: RichText) {
    let width = ui.max_rect().width() - 24.0;
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        width,
        TextStyle::Body,
    );
    let pos = center - galley.size() / 2.0;
    ui.painter().galley(pos, galley, ui.visuals().text_color());
    // Keeps the text visible to screen readers and tests.
    let _ = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(center, vec2(1.0, 1.0))));
}
