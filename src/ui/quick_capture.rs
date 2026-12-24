use eframe::egui;
use eframe::egui::{Color32, CornerRadius, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::ui::note_window::paint_close_button_with_tooltip;
use crate::ui::theme::{bold_font, contrasting_text_color, style_surface};

pub const QUICK_CAPTURE_WIDTH: f32 = 420.0;
pub const QUICK_CAPTURE_HEIGHT: f32 = 96.0;

/// Color palette for the Quick Capture popup, adapted to the active light/dark theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QuickCapturePalette {
    bg: Color32,
    input_bg: Color32,
    header: Color32,
    border: Color32,
    text: Color32,
    header_text: Color32,
    hint: Color32,
    selection_bg: Color32,
    selection_stroke: Color32,
}

fn quick_capture_palette(dark_mode: bool) -> QuickCapturePalette {
    if dark_mode {
        let bg = Color32::from_rgb(0x24, 0x24, 0x24);
        let header = Color32::from_rgb(0x3B, 0x33, 0x1C);
        QuickCapturePalette {
            bg,
            input_bg: Color32::from_rgb(0x1A, 0x1A, 0x1A),
            header,
            border: Color32::from_white_alpha(36),
            text: contrasting_text_color(bg),
            header_text: contrasting_text_color(header),
            hint: Color32::from_rgb(0x9E, 0x9E, 0x9E),
            selection_bg: Color32::from_rgb(0x3D, 0x5A, 0x7A),
            selection_stroke: Color32::from_rgb(0x9C, 0xC3, 0xE8),
        }
    } else {
        let bg = Color32::WHITE;
        let header = Color32::from_rgb(0xFF, 0xF3, 0xB0);
        QuickCapturePalette {
            bg,
            input_bg: Color32::WHITE,
            header,
            border: Color32::from_black_alpha(32),
            text: contrasting_text_color(bg),
            header_text: contrasting_text_color(header),
            hint: Color32::from_rgb(0x61, 0x66, 0x70),
            selection_bg: Color32::from_rgb(0xFF, 0xE0, 0x82),
            selection_stroke: Color32::from_rgb(0xB2, 0x8A, 0x1E),
        }
    }
}

#[derive(Debug, Default)]
pub struct QuickCaptureActions {
    pub submit_text: Option<String>,
    pub cancel: bool,
}

/// Renders the lightweight center-screen Quick Capture popup (`Enter` to save, `Esc` to cancel).
pub fn render_quick_capture(
    ctx: &egui::Context,
    draft: &mut String,
    just_opened: &mut bool,
) -> QuickCaptureActions {
    let mut actions = QuickCaptureActions::default();

    let dark_mode = ctx.style().visuals.dark_mode;
    let palette = quick_capture_palette(dark_mode);
    let text_color = palette.text;
    let header_text_color = palette.header_text;

    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        actions.cancel = true;
    }

    let panel_frame = egui::Frame::new()
        .fill(palette.bg)
        .inner_margin(0.0)
        .stroke(Stroke::new(1.0_f32, palette.border));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ctx, |ui| {
            style_surface(ui, text_color);
            let full_rect = ui.max_rect();
            let header_rect =
                Rect::from_min_size(full_rect.min, Vec2::new(full_rect.width(), 32.0));
            ui.painter().rect_filled(header_rect, 0.0, palette.header);
            ui.painter().line_segment(
                [
                    Pos2::new(header_rect.left(), header_rect.bottom()),
                    Pos2::new(header_rect.right(), header_rect.bottom()),
                ],
                Stroke::new(1.0_f32, palette.border),
            );

            let drag_resp = ui.interact(header_rect, ui.id().with("qc_drag"), Sense::drag());
            if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Quick Capture — Enter simpan, Esc batal")
                            .font(bold_font(12.0))
                            .color(header_text_color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        if paint_close_button_with_tooltip(ui, header_text_color, "Batal (Esc)")
                            .clicked()
                        {
                            actions.cancel = true;
                        }
                    });
                });
            });

            let body_rect = Rect::from_min_max(
                Pos2::new(full_rect.left(), header_rect.bottom()),
                full_rect.max,
            )
            .shrink(12.0);

            ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                let visuals = ui.visuals_mut();
                visuals.extreme_bg_color = palette.input_bg;
                visuals.selection.bg_fill = palette.selection_bg;
                visuals.selection.stroke = Stroke::new(1.0_f32, palette.selection_stroke);
                visuals.text_cursor.stroke = Stroke::new(2.0_f32, text_color);

                ui.horizontal_centered(|ui| {
                    let input_id = ui.id().with("quick_capture_input");
                    let input_w = (ui.available_width() - 68.0).max(120.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(draft)
                            .horizontal_align(egui::Align::LEFT)
                            .vertical_align(egui::Align::Center)
                            .desired_width(input_w - 16.0)
                            .min_size(Vec2::new(input_w, 32.0))
                            .margin(egui::Margin::symmetric(8, 4))
                            .id(input_id)
                            .font(egui::FontId::proportional(14.0))
                            .text_color(text_color)
                            .background_color(palette.input_bg)
                            .hint_text(
                                RichText::new("Tulis ide atau tugas kilat...").color(palette.hint),
                            ),
                    );

                    if *just_opened {
                        resp.request_focus();
                        *just_opened = false;
                    }

                    let enter_pressed =
                        resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                    let save_clicked = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Simpan")
                                    .font(bold_font(12.0))
                                    .color(header_text_color),
                            )
                            .fill(palette.header)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(64.0, 32.0)),
                        )
                        .clicked();

                    if (enter_pressed || save_clicked) && !draft.trim().is_empty() {
                        actions.submit_text = Some(draft.trim().to_owned());
                        draft.clear();
                    }
                });
            });
        });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32
    }

    #[test]
    fn dark_palette_uses_light_text_for_contrast() {
        let p = quick_capture_palette(true);
        assert!(luminance(p.bg) < 80.0);
        assert!(luminance(p.input_bg) < 80.0);
        assert!(luminance(p.text) > 180.0);
        assert!(luminance(p.header_text) > 180.0);
        assert!(luminance(p.text) - luminance(p.input_bg) > 120.0);
    }

    #[test]
    fn light_palette_uses_dark_text_for_contrast() {
        let p = quick_capture_palette(false);
        assert!(luminance(p.bg) > 200.0);
        assert!(luminance(p.input_bg) > 200.0);
        assert!(luminance(p.text) < 80.0);
        assert!(luminance(p.header_text) < 80.0);
        assert!(luminance(p.input_bg) - luminance(p.text) > 120.0);
    }

    #[test]
    fn palette_text_matches_background_luminance_for_both_themes() {
        for dark_mode in [true, false] {
            let p = quick_capture_palette(dark_mode);
            assert_eq!(p.text, contrasting_text_color(p.bg));
            assert_eq!(p.header_text, contrasting_text_color(p.header));
            let input_contrast = (luminance(p.text) - luminance(p.input_bg)).abs();
            assert!(input_contrast > 120.0);
        }
    }
}
