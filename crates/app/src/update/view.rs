//! The strip at the top of the window and the line at the bottom.

use eframe::egui::{self, vec2, Align, Layout, RichText, Sense, Stroke, Ui};

use super::{current_version, Check, Command, Stage, Step, Updater};
use crate::theme::{strong, Palette};

fn primary(ui: &mut Ui, p: Palette, label: &str, enabled: bool) -> bool {
    let (text, fill) = if enabled {
        (p.on_accent, p.accent_fill)
    } else {
        (p.text, p.border)
    };
    let button = egui::Button::new(strong(label, 14.0).color(text))
        .fill(fill)
        .stroke(Stroke::NONE)
        .min_size(vec2(110.0, 30.0));
    ui.add_enabled(enabled, button).clicked()
}

/// A cross drawn like the one on a row of the list: the fonts have no such sign.
fn close(ui: &mut Ui, p: Palette, commands: &mut Vec<Command>) {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Закрыть"));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, p.hover);
    }
    let color = if response.hovered() { p.text } else { p.muted };
    let stroke = Stroke::new(1.5, color);
    let (c, arm) = (rect.center(), 4.5);
    ui.painter()
        .line_segment([c + vec2(-arm, -arm), c + vec2(arm, arm)], stroke);
    ui.painter()
        .line_segment([c + vec2(arm, -arm), c + vec2(-arm, arm)], stroke);
    if response.on_hover_text("Закрыть").clicked() {
        commands.push(Command::Dismiss);
    }
}

/// Buttons on the right, a title and a note in what is left of the line.
fn line(
    ui: &mut Ui,
    title: &str,
    note: &str,
    note_color: egui::Color32,
    buttons: impl FnOnce(&mut Ui),
) {
    let size = vec2(ui.available_width(), 34.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        buttons(ui);
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(strong(title, 14.0)).truncate());
            if !note.is_empty() {
                let note = RichText::new(note).size(12.0).color(note_color);
                ui.add(egui::Label::new(note).wrap());
            }
        });
    });
}

/// Nothing at all unless there is something to say.
pub fn strip(
    ui: &mut Ui,
    updater: &Updater,
    converting: bool,
    p: Palette,
    commands: &mut Vec<Command>,
) {
    if updater.hidden && updater.notice.is_none() {
        return;
    }
    if updater.offer.is_none() && updater.notice.is_none() {
        return;
    }
    let frame = egui::Frame::new()
        .fill(p.accent_soft)
        .inner_margin(egui::Margin::symmetric(16, 8));
    egui::Panel::top("update").frame(frame).show(ui, |ui| {
        if let Some(notice) = &updater.notice {
            line(ui, notice, "", p.muted, |ui| {
                close(ui, p, commands);
                if ui.button("Открыть страницу").clicked() {
                    commands.push(Command::OpenPage);
                }
            });
            return;
        }
        let Some(release) = &updater.offer else {
            return;
        };
        let version = release.version;
        let available = format!("Вышла версия {version}");
        let after = "Обновить можно после конвертации.";
        if let Some(why) = &updater.blocked {
            let why = format!("Сама обновиться не может: {why}.");
            line(ui, &available, &why, p.warn, |ui| {
                close(ui, p, commands);
                if primary(ui, p, "Открыть страницу", true) {
                    commands.push(Command::OpenPage);
                }
            });
            return;
        }
        match &updater.stage {
            Stage::Offered => {
                let note = if converting { after } else { &release.notes };
                line(ui, &available, note, p.muted, |ui| {
                    close(ui, p, commands);
                    if primary(ui, p, "Обновить", !converting) {
                        commands.push(Command::Download);
                    }
                });
            }
            Stage::Working(step) => {
                let title = match step {
                    Step::Downloading(done) => {
                        format!("Скачиваю версию {version}… {:.0} %", done * 100.0)
                    }
                    Step::Checking => format!("Проверяю версию {version}…"),
                };
                line(ui, &title, "", p.muted, |ui| {
                    if ui.button("Отмена").clicked() {
                        commands.push(Command::Cancel);
                    }
                    if *step == Step::Checking {
                        ui.add(egui::Spinner::new().color(p.accent));
                    }
                });
                if let Step::Downloading(done) = step {
                    let bar = egui::ProgressBar::new(*done)
                        .desired_height(6.0)
                        .fill(p.accent);
                    ui.add(bar);
                }
            }
            Stage::Ready(_) | Stage::Quitting => {
                let title = format!("Версия {version} скачана");
                let note = if converting {
                    after
                } else if updater.open_twice {
                    "Закройте другие окна StickGo и нажмите ещё раз."
                } else {
                    "Программа закроется и откроется уже новой."
                };
                let ready = !converting && !updater.quitting();
                line(ui, &title, note, p.muted, |ui| {
                    close(ui, p, commands);
                    if primary(ui, p, "Перезапустить", ready) {
                        commands.push(Command::Restart);
                    }
                });
            }
            Stage::Failed(why) => {
                line(
                    ui,
                    "Обновиться не получилось",
                    why,
                    p.danger,
                    |ui| {
                        close(ui, p, commands);
                        if primary(ui, p, "Повторить", !converting) {
                            commands.push(Command::Download);
                        }
                        if ui.button("Открыть страницу").clicked() {
                            commands.push(Command::OpenPage);
                        }
                    },
                );
            }
        }
    });
}

/// The version, and the check by hand.
pub fn footer(ui: &mut Ui, updater: &Updater, p: Palette, commands: &mut Vec<Command>) {
    let frame = egui::Frame::new()
        .fill(p.surface)
        .inner_margin(egui::Margin {
            left: 16,
            right: 16,
            top: 0,
            bottom: 4,
        });
    let panel = egui::Panel::bottom("version")
        .frame(frame)
        .show_separator_line(false);
    panel.show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 16.0;
        ui.spacing_mut().button_padding = vec2(4.0, 0.0);
        let small = |text: &str| RichText::new(text).size(11.0).color(p.muted);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(small(&format!("StickGo {}", current_version())));
            if updater.config.is_none() {
                return;
            }
            let checking = updater.check == Check::Running;
            let button = egui::Button::new(small("Проверить обновления").underline()).frame(false);
            if ui.add_enabled(!checking, button).clicked() {
                commands.push(Command::Check);
            }
            match &updater.check {
                Check::Quiet => {}
                Check::Running => {
                    ui.label(small("Проверяю…"));
                }
                Check::UpToDate => {
                    ui.label(small("У вас последняя версия"));
                }
                Check::Failed(why) => {
                    let text = format!("Не удалось проверить: {why}");
                    let label = egui::Label::new(small(&text).color(p.danger)).truncate();
                    ui.add(label).on_hover_text(text);
                }
            }
        });
    });
}
