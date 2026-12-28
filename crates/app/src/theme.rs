//! Colours, spacing and the font. One accent; both themes follow the system.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontFamily, FontId, RichText, Stroke, TextStyle, Theme,
};

pub const RADIUS: u8 = 10;
pub const GAP: f32 = 12.0;
#[cfg(windows)]
const SEMIBOLD: &str = "semibold";

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Accent for lines and text.
    pub accent: Color32,
    /// The green of the logo, behind `on_accent`. White on it is unreadable.
    pub accent_fill: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub success: Color32,
}

const LIGHT: Palette = Palette {
    background: Color32::from_rgb(0xF3, 0xF5, 0xF4),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    hover: Color32::from_rgb(0xEA, 0xF0, 0xEC),
    border: Color32::from_rgb(0xD2, 0xD8, 0xD4),
    text: Color32::from_rgb(0x17, 0x1A, 0x18),
    muted: Color32::from_rgb(0x56, 0x60, 0x5A),
    accent: Color32::from_rgb(0x1B, 0x7A, 0x41),
    accent_fill: Color32::from_rgb(0x41, 0xC0, 0x6D),
    on_accent: Color32::from_rgb(0x0B, 0x1A, 0x10),
    accent_soft: Color32::from_rgb(0xE0, 0xF4, 0xE7),
    warn: Color32::from_rgb(0x87, 0x52, 0x00),
    danger: Color32::from_rgb(0xB3, 0x26, 0x1E),
    success: Color32::from_rgb(0x1C, 0x74, 0x42),
};

const DARK: Palette = Palette {
    background: Color32::from_rgb(0x15, 0x17, 0x16),
    surface: Color32::from_rgb(0x1F, 0x22, 0x21),
    hover: Color32::from_rgb(0x29, 0x2D, 0x2B),
    border: Color32::from_rgb(0x3A, 0x40, 0x3D),
    text: Color32::from_rgb(0xEC, 0xF0, 0xED),
    muted: Color32::from_rgb(0xA2, 0xAB, 0xA6),
    accent: Color32::from_rgb(0x5F, 0xD4, 0x8A),
    accent_fill: Color32::from_rgb(0x41, 0xC0, 0x6D),
    on_accent: Color32::from_rgb(0x0B, 0x1A, 0x10),
    accent_soft: Color32::from_rgb(0x1B, 0x36, 0x25),
    warn: Color32::from_rgb(0xF0, 0xB4, 0x4C),
    danger: Color32::from_rgb(0xFF, 0x8D, 0x84),
    success: Color32::from_rgb(0x6A, 0xD3, 0x96),
};

pub fn palette(dark: bool) -> Palette {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

/// Text in the semibold weight of the system font.
pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    let text = RichText::new(text.into()).size(size);
    // Segoe UI is not a variable font: its semibold is a family of its own.
    #[cfg(windows)]
    return text.family(FontFamily::Name(SEMIBOLD.into()));
    #[cfg(not(windows))]
    text.variation("wght", 600.0)
}

pub fn install(ctx: &egui::Context) {
    install_system_font(ctx);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.interaction.selectable_labels = false;
        for (text_style, size) in [
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Small, 12.0),
            (TextStyle::Heading, 18.0),
        ] {
            style
                .text_styles
                .insert(text_style, FontId::new(size, FontFamily::Proportional));
        }
    });
    for theme in [Theme::Light, Theme::Dark] {
        let p = palette(theme == Theme::Dark);
        ctx.style_mut_of(theme, |style| apply(&mut style.visuals, p));
    }
}

fn apply(visuals: &mut egui::Visuals, p: Palette) {
    visuals.panel_fill = p.background;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.extreme_bg_color = p.surface;
    visuals.weak_text_color = Some(p.muted);
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (widget, fill, outline) in [
        (&mut widgets.inactive, p.surface, p.border),
        (&mut widgets.hovered, p.hover, p.accent),
        (&mut widgets.active, p.accent_soft, p.accent),
        (&mut widgets.open, p.hover, p.border),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, outline);
        widget.fg_stroke = Stroke::new(1.0, p.text);
        widget.corner_radius = CornerRadius::same(8);
        widget.expansion = 0.0;
    }
}

/// Segoe UI, so the window reads like the rest of Windows. egui's own fonts
/// stay as fallback, also if the files are missing.
#[cfg(windows)]
fn install_system_font(ctx: &egui::Context) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let folder = std::path::Path::new(&windows).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    // The family must exist even without the file, or drawing `strong` panics.
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), fallback);
    for (file, name, family) in [
        ("segoeui.ttf", "system", FontFamily::Proportional),
        ("seguisb.ttf", SEMIBOLD, FontFamily::Name(SEMIBOLD.into())),
    ] {
        let Ok(bytes) = std::fs::read(folder.join(file)) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    ctx.set_fonts(fonts);
}

/// San Francisco, so the window reads like the rest of macOS. egui's own fonts stay as fallback.
#[cfg(not(windows))]
fn install_system_font(ctx: &egui::Context) {
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("system".into(), Arc::new(FontData::from_owned(bytes)));
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "system".into());
    ctx.set_fonts(fonts);
}
