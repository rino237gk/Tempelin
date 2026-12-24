use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Stroke};

use crate::models::NoteTheme;

pub const FONT_FAMILY_BOLD: &str = "Bold";
pub const FONT_FAMILY_ITALIC: &str = "Italic";
pub const FONT_FAMILY_BOLD_ITALIC: &str = "BoldItalic";

#[derive(Debug, Clone, Copy, Default)]
pub struct LoadedFontCaps {
    pub has_native_italic: bool,
    pub has_native_bold_italic: bool,
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(FONT_FAMILY_BOLD.into()))
}

#[derive(Clone, Copy)]
pub(super) struct PanelColors {
    pub canvas: Color32,
    pub surface: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub danger: Color32,
    pub line: Color32,
}

impl PanelColors {
    pub fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                canvas: rgb(25, 29, 36),
                surface: rgb(35, 41, 50),
                ink: rgb(241, 245, 249),
                muted: rgb(183, 194, 208),
                accent: rgb(125, 224, 207),
                on_accent: rgb(12, 47, 46),
                success: rgb(135, 223, 175),
                danger: rgb(255, 158, 158),
                line: Color32::from_white_alpha(30),
            }
        } else {
            Self {
                canvas: rgb(245, 247, 249),
                surface: Color32::WHITE,
                ink: rgb(29, 38, 51),
                muted: rgb(83, 99, 118),
                accent: rgb(9, 103, 96),
                on_accent: Color32::WHITE,
                success: rgb(22, 106, 68),
                danger: rgb(177, 44, 58),
                line: Color32::from_black_alpha(30),
            }
        }
    }
}

/// Scope colors to this viewport. A light note can be open beside a dark one.
pub(super) fn style_surface(ui: &mut egui::Ui, ink: Color32) {
    let style = ui.style_mut();
    style.spacing.item_spacing = egui::vec2(4.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 6.0,
        floating_width: 3.0,
        floating_allocated_width: 0.0,
        dormant_handle_opacity: 0.26,
        active_handle_opacity: 0.42,
        interact_handle_opacity: 0.65,
        ..egui::style::ScrollStyle::floating()
    };
    let v = &mut style.visuals;
    // A steady caret avoids scheduling a redraw of every immediate viewport while idle.
    v.text_cursor.blink = false;
    v.text_cursor.stroke = Stroke::new(1.5_f32, ink);
    v.selection.bg_fill = ink.gamma_multiply(0.20);
    v.selection.stroke = Stroke::new(1.0_f32, ink);
    v.override_text_color = Some(ink);
    v.extreme_bg_color = ink.gamma_multiply(0.05);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, ink.gamma_multiply(0.14));
    v.widgets.noninteractive.fg_stroke.color = ink;
    for (widget, alpha) in [
        (&mut v.widgets.inactive, 0.06),
        (&mut v.widgets.hovered, 0.11),
        (&mut v.widgets.active, 0.16),
        (&mut v.widgets.open, 0.14),
    ] {
        widget.corner_radius = egui::CornerRadius::same(6);
        widget.weak_bg_fill = ink.gamma_multiply(alpha);
        widget.bg_fill = ink.gamma_multiply(alpha);
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke.color = ink;
        widget.expansion = 0.0;
    }
}

/// Registers Regular, Bold, Italic, and BoldItalic fonts (from Windows Segoe UI with egui defaults as fallback).
pub fn configure_fonts(ctx: &egui::Context) -> LoadedFontCaps {
    let mut fonts = egui::FontDefinitions::default();
    let mut caps = LoadedFontCaps::default();

    let default_proportional = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let font_dir = windows_fonts_dir();

    if let Some(regular_bytes) = load_font_file(&font_dir, "segoeui.ttf") {
        fonts.font_data.insert(
            "segoeui_regular".to_owned(),
            Arc::new(egui::FontData::from_owned(regular_bytes)),
        );
        let mut prop = vec!["segoeui_regular".to_owned()];
        prop.extend(default_proportional.iter().cloned());
        fonts.families.insert(egui::FontFamily::Proportional, prop);
    }

    let mut bold_family = Vec::new();
    if let Some(bold_bytes) = load_font_file(&font_dir, "segoeuib.ttf") {
        fonts.font_data.insert(
            "segoeui_bold".to_owned(),
            Arc::new(egui::FontData::from_owned(bold_bytes)),
        );
        bold_family.push("segoeui_bold".to_owned());
    }
    if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
        bold_family.extend(prop.iter().cloned());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(FONT_FAMILY_BOLD.into()), bold_family);

    let mut italic_family = Vec::new();
    if let Some(italic_bytes) = load_font_file(&font_dir, "segoeuii.ttf") {
        fonts.font_data.insert(
            "segoeui_italic".to_owned(),
            Arc::new(egui::FontData::from_owned(italic_bytes)),
        );
        italic_family.push("segoeui_italic".to_owned());
        caps.has_native_italic = true;
    }
    if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
        italic_family.extend(prop.iter().cloned());
    }
    fonts.families.insert(
        egui::FontFamily::Name(FONT_FAMILY_ITALIC.into()),
        italic_family,
    );

    let mut bold_italic_family = Vec::new();
    if let Some(bi_bytes) = load_font_file(&font_dir, "segoeuiz.ttf") {
        fonts.font_data.insert(
            "segoeui_bold_italic".to_owned(),
            Arc::new(egui::FontData::from_owned(bi_bytes)),
        );
        bold_italic_family.push("segoeui_bold_italic".to_owned());
        caps.has_native_bold_italic = true;
    }
    if let Some(bold) = fonts
        .families
        .get(&egui::FontFamily::Name(FONT_FAMILY_BOLD.into()))
    {
        bold_italic_family.extend(bold.iter().cloned());
    }
    fonts.families.insert(
        egui::FontFamily::Name(FONT_FAMILY_BOLD_ITALIC.into()),
        bold_italic_family,
    );

    ctx.set_fonts(fonts);
    caps
}

fn windows_fonts_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"))
}

fn load_font_file(dir: &Path, filename: &str) -> Option<Vec<u8>> {
    std::fs::read(dir.join(filename)).ok()
}

/// Built-in sticky note color palettes.
pub fn default_themes() -> Vec<NoteTheme> {
    vec![
        NoteTheme {
            id: String::from("yellow"),
            name: String::from("Kuning Klasik"),
            bg_hex: String::from("#FFF6C9"),
            header_hex: String::from("#FFDD77"),
            text_hex: String::from("#392F1B"),
        },
        NoteTheme {
            id: String::from("blue"),
            name: String::from("Biru Langit"),
            bg_hex: String::from("#E1F1FF"),
            header_hex: String::from("#9BD2FF"),
            text_hex: String::from("#1A2733"),
        },
        NoteTheme {
            id: String::from("green"),
            name: String::from("Hijau Mint"),
            bg_hex: String::from("#DDF6E8"),
            header_hex: String::from("#92DDB9"),
            text_hex: String::from("#1B2E1E"),
        },
        NoteTheme {
            id: String::from("pink"),
            name: String::from("Merah Muda"),
            bg_hex: String::from("#FFE5EE"),
            header_hex: String::from("#FFACCA"),
            text_hex: String::from("#331823"),
        },
        NoteTheme {
            id: String::from("dark"),
            name: String::from("Mode Gelap"),
            bg_hex: String::from("#242933"),
            header_hex: String::from("#181D26"),
            text_hex: String::from("#F2F5FA"),
        },
    ]
}

/// Parses a `#RRGGBB` hex string into `egui::Color32`, falling back to classic sticky yellow.
pub fn parse_hex_color(hex: &str) -> egui::Color32 {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6
        && trimmed.is_ascii()
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        )
    {
        return egui::Color32::from_rgb(r, g, b);
    }

    egui::Color32::from_rgb(0xFF, 0xF5, 0x9D)
}

/// Resolves a theme by ID, falling back to the first theme (or classic yellow).
pub fn resolve_theme<'a>(themes: &'a [NoteTheme], theme_id: &str) -> Cow<'a, NoteTheme> {
    themes
        .iter()
        .find(|t| t.id == theme_id)
        .or_else(|| themes.first())
        .map(Cow::Borrowed)
        .unwrap_or_else(|| Cow::Owned(default_themes().into_iter().next().expect("default theme")))
}

/// Returns `true` if `id` belongs to one of the built-in Tempelin palettes.
pub fn is_builtin_theme_id(id: &str) -> bool {
    matches!(id, "yellow" | "blue" | "green" | "pink" | "dark")
}

/// Formats an `egui::Color32` into an uppercase `#RRGGBB` hex string.
pub fn color_to_hex(color: egui::Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// Validates and normalizes a 6-digit hex color string into `#RRGGBB`.
pub fn normalize_hex_color(hex: &str) -> Option<String> {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{}", trimmed.to_ascii_uppercase()))
    } else {
        None
    }
}

fn luminance(color: Color32) -> f32 {
    let rgb = egui::Rgba::from(color);
    0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Keep saved custom colors intact, correcting only the displayed foreground.
pub(super) fn readable_text(bg: Color32, preferred: Color32) -> Color32 {
    if contrast(bg, preferred) >= 4.5 {
        preferred
    } else {
        contrasting_text_color(bg)
    }
}

pub fn contrasting_text_color(bg: Color32) -> Color32 {
    let light = luminance(bg) < 0.179;
    let ink = Color32::from_gray(if light { 242 } else { 30 });
    if contrast(bg, ink) >= 4.5 {
        ink
    } else if light {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

/// Chooses readable light or dark text hex based on background perceived luminance.
pub fn contrasting_text_hex(bg: egui::Color32) -> String {
    color_to_hex(contrasting_text_color(bg))
}

/// Darkens an RGB color by `factor` in `[0.0, 1.0]`.
pub fn darken(color: egui::Color32, factor: f32) -> egui::Color32 {
    let f = (1.0 - factor).clamp(0.0, 1.0);
    egui::Color32::from_rgba_unmultiplied(
        (color.r() as f32 * f) as u8,
        (color.g() as f32 * f) as u8,
        (color.b() as f32 * f) as u8,
        color.a(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_color_parses_valid_and_falls_back_on_invalid() {
        assert_eq!(
            parse_hex_color("#FBC02D"),
            egui::Color32::from_rgb(0xFB, 0xC0, 0x2D)
        );
        assert_eq!(
            parse_hex_color("2B2B2B"),
            egui::Color32::from_rgb(0x2B, 0x2B, 0x2B)
        );
        assert_eq!(
            parse_hex_color("invalid"),
            egui::Color32::from_rgb(0xFF, 0xF5, 0x9D)
        );
    }

    #[test]
    fn foreground_is_readable_on_body_and_header_independently() {
        for theme in default_themes() {
            let ink = parse_hex_color(&theme.text_hex);
            for surface in [&theme.bg_hex, &theme.header_hex] {
                let bg = parse_hex_color(surface);
                assert_eq!(readable_text(bg, ink), ink);
            }
        }
        for gray in 0..=255 {
            let bg = Color32::from_gray(gray);
            assert!(contrast(bg, readable_text(bg, bg)) >= 4.5);
        }
    }

    #[test]
    fn resolve_theme_returns_matching_or_fallback() {
        let themes = default_themes();
        assert_eq!(resolve_theme(&themes, "dark").id, "dark");
        assert_eq!(resolve_theme(&themes, "missing").id, "yellow");
    }

    #[test]
    fn hex_normalization_and_contrast_helpers_work() {
        assert_eq!(normalize_hex_color("abc123"), Some("#ABC123".to_owned()));
        assert_eq!(normalize_hex_color(" #ff00aa "), Some("#FF00AA".to_owned()));
        assert_eq!(normalize_hex_color("#12345"), None);
        assert_eq!(normalize_hex_color("zzzzzz"), None);

        assert_eq!(
            color_to_hex(egui::Color32::from_rgb(0x1E, 0x88, 0xE5)),
            "#1E88E5"
        );
        assert_eq!(
            contrasting_text_hex(egui::Color32::from_rgb(0x1E, 0x1E, 0x1E)),
            "#F2F2F2"
        );
        assert_eq!(
            contrasting_text_hex(egui::Color32::from_rgb(0xFF, 0xF5, 0x9D)),
            "#1E1E1E"
        );
        assert!(is_builtin_theme_id("yellow"));
        assert!(!is_builtin_theme_id("custom-123"));
    }
}
