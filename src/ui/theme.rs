use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;

use crate::models::NoteTheme;

pub const FONT_FAMILY_BOLD: &str = "Bold";
pub const FONT_FAMILY_ITALIC: &str = "Italic";
pub const FONT_FAMILY_BOLD_ITALIC: &str = "BoldItalic";

#[derive(Debug, Clone, Copy, Default)]
pub struct LoadedFontCaps {
    pub has_native_italic: bool,
    pub has_native_bold_italic: bool,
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
            bg_hex: String::from("#FFF59D"),
            header_hex: String::from("#FBC02D"),
            text_hex: String::from("#2D2A1E"),
        },
        NoteTheme {
            id: String::from("blue"),
            name: String::from("Biru Langit"),
            bg_hex: String::from("#BBDEFB"),
            header_hex: String::from("#64B5F6"),
            text_hex: String::from("#1A2733"),
        },
        NoteTheme {
            id: String::from("green"),
            name: String::from("Hijau Mint"),
            bg_hex: String::from("#C8E6C9"),
            header_hex: String::from("#81C784"),
            text_hex: String::from("#1B2E1E"),
        },
        NoteTheme {
            id: String::from("pink"),
            name: String::from("Merah Muda"),
            bg_hex: String::from("#F8BBD0"),
            header_hex: String::from("#F06292"),
            text_hex: String::from("#331823"),
        },
        NoteTheme {
            id: String::from("dark"),
            name: String::from("Mode Gelap"),
            bg_hex: String::from("#2B2B2B"),
            header_hex: String::from("#1E1E1E"),
            text_hex: String::from("#F2F2F2"),
        },
    ]
}

/// Parses a `#RRGGBB` hex string into `egui::Color32`, falling back to classic sticky yellow.
pub fn parse_hex_color(hex: &str) -> egui::Color32 {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6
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
pub fn resolve_theme<'a>(themes: &'a [NoteTheme], theme_id: &str) -> NoteTheme {
    themes
        .iter()
        .find(|t| t.id == theme_id)
        .or_else(|| themes.first())
        .cloned()
        .unwrap_or_else(|| default_themes().into_iter().next().expect("default theme"))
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

/// Perceived luminance of an RGB color (0.0 = black, 255.0 = white).
fn perceived_luminance(color: egui::Color32) -> f32 {
    0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32
}

/// Chooses readable light or dark text color based on background perceived luminance.
pub fn contrasting_text_color(bg: egui::Color32) -> egui::Color32 {
    if perceived_luminance(bg) < 140.0 {
        egui::Color32::from_rgb(0xF2, 0xF2, 0xF2)
    } else {
        egui::Color32::from_rgb(0x1E, 0x1E, 0x1E)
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

        assert_eq!(color_to_hex(egui::Color32::from_rgb(0x1E, 0x88, 0xE5)), "#1E88E5");
        assert_eq!(contrasting_text_hex(egui::Color32::from_rgb(0x1E, 0x1E, 0x1E)), "#F2F2F2");
        assert_eq!(contrasting_text_hex(egui::Color32::from_rgb(0xFF, 0xF5, 0x9D)), "#1E1E1E");
        assert!(is_builtin_theme_id("yellow"));
        assert!(!is_builtin_theme_id("custom-123"));
    }
}
