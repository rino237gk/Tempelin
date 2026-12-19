use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui;
use eframe::egui::{
    Color32, CornerRadius, CursorIcon, FontFamily, FontId, Key, Modifiers, Pos2, Rect,
    ResizeDirection, RichText, Sense, Stroke, TextFormat, Vec2,
};

use crate::images::is_supported_image_extension;
use crate::models::note::{NoteHistory, NoteSnapshot};
use crate::models::{
    Note, NoteTheme, StyleKind, TextStyleFlags, TextStyleRun, clamp_font_size,
    count_words_and_chars, format_reminder_local, is_style_active_on_range,
    parse_local_reminder_input, reminder_in_minutes, step_font_size, step_opacity, style_at_char,
    sync_style_runs_for_edit, toggle_style_on_range,
};
use crate::ui::theme::{
    FONT_FAMILY_BOLD, FONT_FAMILY_BOLD_ITALIC, FONT_FAMILY_ITALIC, LoadedFontCaps, darken,
    parse_hex_color,
};

pub const HEADER_HEIGHT: f32 = 30.0;
pub const COLLAPSED_HEIGHT: f32 = 32.0;
pub const MIN_NOTE_WIDTH: f32 = 200.0;
pub const MIN_NOTE_HEIGHT: f32 = 160.0;

const SWATCH_BAR_HEIGHT: f32 = 28.0;
const TAG_BAR_HEIGHT: f32 = 30.0;
const REMINDER_BAR_HEIGHT: f32 = 56.0;
const APP_PIN_BAR_HEIGHT: f32 = 56.0;
const TOOLBAR_HEIGHT: f32 = 28.0;
const RESIZE_MARGIN: f32 = 6.0;

#[derive(Debug, Clone)]
pub enum DroppedImageInput {
    Path(PathBuf),
    Bytes(Vec<u8>),
}

#[derive(Default)]
pub struct EditorFormatState {
    pub last_selection: Option<(usize, usize)>,
    pub active_style: TextStyleFlags,
    pub last_caret: Option<usize>,
    pub manual_style_override: bool,
    pub(crate) history: NoteHistory,
}

pub struct NoteUiPanels<'a> {
    pub theme_picker_open: &'a mut bool,
    pub checklist_open: &'a mut bool,
    pub checklist_draft: &'a mut String,
    pub tag_editor_open: &'a mut bool,
    pub tag_draft: &'a mut String,
    pub reminder_editor_open: &'a mut bool,
    pub reminder_draft: &'a mut String,
    pub reminder_error: &'a mut Option<String>,
    pub app_pin_editor_open: &'a mut bool,
    pub app_pin_draft: &'a mut String,
    pub loaded_textures: &'a HashMap<String, egui::TextureHandle>,
    pub editor_state: &'a mut EditorFormatState,
    pub copied_recently: bool,
    pub show_word_count: bool,
}

#[derive(Debug, Default)]
pub struct NoteWindowActions {
    pub changed: bool,
    pub toggle_pin: bool,
    pub toggle_collapse: bool,
    pub toggle_click_through: bool,
    pub toggle_lock: bool,
    pub toggle_privacy_blur: bool,
    pub hide_note: bool,
    pub archive_note: bool,
    pub soft_delete_note: bool,
    pub open_main_panel: bool,
    pub open_theme_creator: bool,
    pub copy_requested: bool,
    pub toggle_word_count: bool,
    pub paste_image_requested: bool,
    pub dropped_images: Vec<DroppedImageInput>,
    pub remove_image: Option<String>,
    pub selected_theme_id: Option<String>,
    pub opacity_changed: Option<f32>,
}

/// Builds a rich `LayoutJob` from `text` and char-indexed `style_runs`.
pub fn build_rich_layout_job(
    text: &str,
    style_runs: &[TextStyleRun],
    wrap_width: f32,
    text_color: Color32,
    font_size: f32,
    font_caps: LoadedFontCaps,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    if text.is_empty() {
        return job;
    }

    let char_to_byte: Vec<usize> = text
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(text.len()))
        .collect();
    let char_len = char_to_byte.len() - 1;

    let mut cursor_char = 0;
    for run in style_runs {
        let start = run.start.min(char_len);
        let end = run.end.min(char_len);
        if start >= end || end <= cursor_char {
            continue;
        }
        let seg_start = start.max(cursor_char);
        if cursor_char < seg_start {
            let slice = &text[char_to_byte[cursor_char]..char_to_byte[seg_start]];
            job.append(
                slice,
                0.0,
                text_format_for_flags(
                    TextStyleFlags::default(),
                    text_color,
                    font_size,
                    font_caps,
                ),
            );
        }

        let slice = &text[char_to_byte[seg_start]..char_to_byte[end]];
        job.append(
            slice,
            0.0,
            text_format_for_flags(run.flags(), text_color, font_size, font_caps),
        );
        cursor_char = end;
    }

    if cursor_char < char_len {
        let slice = &text[char_to_byte[cursor_char]..char_to_byte[char_len]];
        job.append(
            slice,
            0.0,
            text_format_for_flags(
                TextStyleFlags::default(),
                text_color,
                font_size,
                font_caps,
            ),
        );
    }

    job
}

fn text_format_for_flags(
    flags: TextStyleFlags,
    text_color: Color32,
    font_size: f32,
    font_caps: LoadedFontCaps,
) -> TextFormat {
    let family = match (flags.bold, flags.italic) {
        (true, true) => FontFamily::Name(FONT_FAMILY_BOLD_ITALIC.into()),
        (true, false) => FontFamily::Name(FONT_FAMILY_BOLD.into()),
        (false, true) => FontFamily::Name(FONT_FAMILY_ITALIC.into()),
        (false, false) => FontFamily::Proportional,
    };

    let synthetic_italics = flags.italic
        && !((flags.bold && font_caps.has_native_bold_italic)
            || (!flags.bold && font_caps.has_native_italic));

    TextFormat {
        font_id: FontId::new(font_size, family),
        color: text_color,
        italics: synthetic_italics,
        underline: if flags.underline {
            Stroke::new(1.0_f32, text_color)
        } else {
            Stroke::NONE
        },
        strikethrough: if flags.strikethrough {
            Stroke::new(1.0_f32, text_color)
        } else {
            Stroke::NONE
        },
        ..Default::default()
    }
}

/// Renders a frameless sticky note window with drag bar, collapse, theme picker,
/// tags, reminders, lock mode, font zoom, header-scroll opacity, and rich text toolbar.
pub fn render_note_window(
    ctx: &egui::Context,
    note: &mut Note,
    themes: &[NoteTheme],
    theme: &NoteTheme,
    mut panels: NoteUiPanels<'_>,
    font_caps: LoadedFontCaps,
) -> NoteWindowActions {
    let mut actions = NoteWindowActions::default();
    if !note.is_locked && apply_history_shortcuts(ctx, note, &mut panels.editor_state.history) {
        let history = std::mem::take(&mut panels.editor_state.history);
        *panels.editor_state = EditorFormatState {
            history,
            ..Default::default()
        };
        actions.changed = true;
    }
    let before = (!note.is_locked
        && ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Ime(_)
                        | egui::Event::PointerButton { .. }
                )
            })
        }))
    .then(|| NoteSnapshot::capture(note));

    let bg_color = parse_hex_color(&theme.bg_hex);
    let header_color = parse_hex_color(&theme.header_hex);
    let text_color = parse_hex_color(&theme.text_hex);
    let border_color = darken(header_color, 0.22);

    let panel_frame = egui::Frame::new()
        .fill(bg_color)
        .inner_margin(0.0)
        .stroke(Stroke::new(1.0_f32, border_color));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ctx, |ui| {
            let full_rect = ui.max_rect();
            handle_frameless_resize(ctx, ui, full_rect, note.is_collapsed);

            // 1. Custom Drag Bar (Header)
            let header_rect =
                Rect::from_min_size(full_rect.min, Vec2::new(full_rect.width(), HEADER_HEIGHT));
            ui.painter().rect_filled(header_rect, 0.0, header_color);
            ui.painter().line_segment(
                [
                    Pos2::new(header_rect.left(), header_rect.bottom()),
                    Pos2::new(header_rect.right(), header_rect.bottom()),
                ],
                Stroke::new(1.0_f32, border_color),
            );

            // Header scroll wheel opacity adjustment (30% - 100%), ignored while Ctrl is held.
            let header_hovered = ctx.input(|i| {
                !i.modifiers.ctrl
                    && i.pointer
                        .hover_pos()
                        .is_some_and(|pos| header_rect.contains(pos))
            });
            if header_hovered {
                let scroll_y = ctx.input(|i| i.raw_scroll_delta.y);
                if scroll_y.abs() > 0.0 {
                    let next_opacity = step_opacity(note.opacity, scroll_y);
                    if (next_opacity - note.opacity).abs() > f32::EPSILON {
                        note.opacity = next_opacity;
                        actions.opacity_changed = Some(next_opacity);
                        actions.changed = true;
                    }
                }
            }

            // Background drag & double-click roll-up sense on the header.
            let drag_resp = ui.interact(
                header_rect.shrink2(Vec2::new(RESIZE_MARGIN, 0.0)),
                ui.id().with("header_drag"),
                Sense::click_and_drag(),
            );
            if drag_resp.double_clicked() {
                actions.toggle_collapse = true;
            } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }
            drag_resp.context_menu(|ui| {
                if ui.button("Buka Notes Manager").clicked() {
                    actions.open_main_panel = true;
                    ui.close_menu();
                }
                let lock_label = if note.is_locked {
                    "Buka Kunci (Izinkan Edit)"
                } else {
                    "Kunci Catatan (Read-Only)"
                };
                if ui.button(lock_label).clicked() {
                    actions.toggle_lock = true;
                    ui.close_menu();
                }
                let ghost_label = if note.is_click_through {
                    "Matikan Ghost Mode"
                } else {
                    "Ghost Mode (Click-Through)"
                };
                if ui.button(ghost_label).clicked() {
                    actions.toggle_click_through = true;
                    ui.close_menu();
                }
                let blur_label = if note.is_privacy_blur {
                    "Matikan Privacy Blur"
                } else {
                    "Privacy Blur (Hover untuk lihat)"
                };
                if ui.button(blur_label).clicked() {
                    actions.toggle_privacy_blur = true;
                    ui.close_menu();
                }
                if ui.button("Sematkan ke Aplikasi...").clicked() {
                    let next = !*panels.app_pin_editor_open;
                    *panels.app_pin_editor_open = next;
                    if next {
                        *panels.theme_picker_open = false;
                        *panels.tag_editor_open = false;
                        *panels.reminder_editor_open = false;
                    }
                    ui.close_menu();
                }
                let word_label = if panels.show_word_count {
                    "Sembunyikan jumlah kata"
                } else {
                    "Tampilkan jumlah kata"
                };
                if ui.button(word_label).clicked() {
                    actions.toggle_word_count = true;
                    ui.close_menu();
                }
                if ui.button("Sembunyikan catatan").clicked() {
                    actions.hide_note = true;
                    ui.close_menu();
                }
                if ui.button("Arsipkan catatan").clicked() {
                    actions.archive_note = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(
                        RichText::new("Pindahkan ke Trash").color(Color32::from_rgb(198, 40, 40)),
                    )
                    .clicked()
                {
                    actions.soft_delete_note = true;
                    ui.close_menu();
                }
            });

            let show_opacity_badge = note.opacity < 0.995;
            let show_ghost_badge = note.is_click_through;
            let show_blur_badge = note.is_privacy_blur;
            let show_app_badge = note.pinned_process.is_some();
            ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(8.0);
                    paint_drag_grip(ui, text_color);
                    ui.add_space(4.0);

                    let right_controls_width = 128.0
                        + if panels.copied_recently { 36.0 } else { 0.0 }
                        + if show_opacity_badge { 32.0 } else { 0.0 }
                        + if show_ghost_badge { 42.0 } else { 0.0 }
                        + if show_blur_badge { 34.0 } else { 0.0 }
                        + if show_app_badge { 28.0 } else { 0.0 };
                    let title_width = (ui.available_width() - right_controls_width).max(32.0);

                    if note.is_locked {
                        let mut ro_title = note.title.as_str();
                        ui.add_sized(
                            [title_width, 20.0],
                            egui::TextEdit::singleline(&mut ro_title)
                                .frame(false)
                                .text_color(text_color)
                                .hint_text(
                                    RichText::new("Judul terkunci")
                                        .color(text_color.gamma_multiply(0.55)),
                                ),
                        );
                    } else {
                        let title_resp = ui.add_sized(
                            [title_width, 20.0],
                            egui::TextEdit::singleline(&mut note.title)
                                .frame(false)
                                .text_color(text_color)
                                .hint_text(
                                    RichText::new("Judul catatan...")
                                        .color(text_color.gamma_multiply(0.55)),
                                ),
                        );
                        if title_resp.changed() {
                            actions.changed = true;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);

                        if paint_close_button_with_tooltip(
                            ui,
                            text_color,
                            "Sembunyikan catatan (tetap tersimpan)",
                        )
                        .clicked()
                        {
                            actions.hide_note = true;
                        }

                        if paint_pin_button(ui, note.is_pinned, header_color, text_color).clicked()
                        {
                            actions.toggle_pin = true;
                        }

                        if paint_collapse_button(ui, note.is_collapsed, text_color).clicked() {
                            actions.toggle_collapse = true;
                        }

                        if paint_lock_button(ui, note.is_locked, header_color, text_color).clicked()
                        {
                            actions.toggle_lock = true;
                        }

                        if paint_theme_button(
                            ui,
                            bg_color,
                            header_color,
                            text_color,
                            *panels.theme_picker_open && !note.is_collapsed,
                        )
                        .clicked()
                        {
                            if note.is_collapsed {
                                if let Some(next_id) = next_theme_id(themes, &note.theme_id) {
                                    actions.selected_theme_id = Some(next_id);
                                }
                            } else {
                                let next = !*panels.theme_picker_open;
                                *panels.theme_picker_open = next;
                                if next {
                                    *panels.tag_editor_open = false;
                                    *panels.reminder_editor_open = false;
                                    *panels.app_pin_editor_open = false;
                                }
                            }
                        }

                        if paint_copy_button(
                            ui,
                            panels.copied_recently,
                            header_color,
                            text_color,
                        )
                        .clicked()
                        {
                            actions.copy_requested = true;
                        }

                        if show_opacity_badge {
                            let pct = (note.opacity * 100.0).round() as u8;
                            ui.label(
                                RichText::new(format!("{pct}%"))
                                    .size(10.5)
                                    .color(text_color.gamma_multiply(0.75)),
                            )
                            .on_hover_text("Scroll di header untuk atur transparansi (30%-100%)");
                        }

                        if show_ghost_badge {
                            ui.label(
                                RichText::new("GHOST")
                                    .size(9.5)
                                    .strong()
                                    .color(text_color.gamma_multiply(0.75)),
                            )
                            .on_hover_text("Ghost Mode aktif — matikan lewat Notes Manager");
                        }

                        if show_blur_badge {
                            ui.label(
                                RichText::new("BLUR")
                                    .size(9.5)
                                    .strong()
                                    .color(text_color.gamma_multiply(0.75)),
                            )
                            .on_hover_text("Privacy Blur aktif — arahkan kursor untuk mengintip isi");
                        }

                        if let Some(proc_name) = &note.pinned_process {
                            ui.label(
                                RichText::new("APP")
                                    .size(9.5)
                                    .strong()
                                    .color(text_color.gamma_multiply(0.75)),
                            )
                            .on_hover_text(format!("Tampil otomatis saat {proc_name} aktif"));
                        }
                    });
                });
            });

            if note.is_collapsed {
                return;
            }

            let mut content_top = header_rect.bottom();

            // 2a. Inline Theme Color Swatch Strip
            if *panels.theme_picker_open && !themes.is_empty() {
                let swatch_rect = Rect::from_min_size(
                    Pos2::new(full_rect.left(), content_top),
                    Vec2::new(full_rect.width(), SWATCH_BAR_HEIGHT),
                );
                content_top = swatch_rect.bottom();

                ui.painter()
                    .rect_filled(swatch_rect, 0.0, darken(bg_color, 0.06));
                ui.painter().line_segment(
                    [
                        Pos2::new(swatch_rect.left(), swatch_rect.bottom()),
                        Pos2::new(swatch_rect.right(), swatch_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, border_color.gamma_multiply(0.5)),
                );

                ui.scope_builder(egui::UiBuilder::new().max_rect(swatch_rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add_space(10.0);
                        for candidate in themes {
                            let is_active = candidate.id == note.theme_id;
                            let swatch_fill = parse_hex_color(&candidate.header_hex);
                            let (btn_rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                            let resp = resp.on_hover_text(&candidate.name);

                            let radius = if resp.hovered() || is_active { 7.5 } else { 6.5 };
                            ui.painter()
                                .circle_filled(btn_rect.center(), radius, swatch_fill);

                            if is_active {
                                ui.painter().circle_stroke(
                                    btn_rect.center(),
                                    8.5,
                                    Stroke::new(1.6_f32, text_color),
                                );
                            } else if resp.hovered() {
                                ui.painter().circle_stroke(
                                    btn_rect.center(),
                                    8.5,
                                    Stroke::new(1.2_f32, text_color.gamma_multiply(0.6)),
                                );
                            }

                            if resp.clicked() {
                                actions.selected_theme_id = Some(candidate.id.clone());
                                *panels.theme_picker_open = false;
                            }
                            ui.add_space(4.0);
                        }

                        if paint_add_button(ui, text_color)
                            .on_hover_text("Buat tema warna kustom")
                            .clicked()
                        {
                            actions.open_theme_creator = true;
                            *panels.theme_picker_open = false;
                        }
                    });
                });
            }

            // 2b. Inline Tag Strip
            if *panels.tag_editor_open {
                let tag_rect = Rect::from_min_size(
                    Pos2::new(full_rect.left(), content_top),
                    Vec2::new(full_rect.width(), TAG_BAR_HEIGHT),
                );
                content_top = tag_rect.bottom();
                render_tag_strip(
                    ctx,
                    ui,
                    tag_rect,
                    note,
                    panels.tag_draft,
                    bg_color,
                    text_color,
                    border_color,
                    &mut actions,
                );
            }

            // 2c. Inline Reminder Strip
            if *panels.reminder_editor_open {
                let rem_rect = Rect::from_min_size(
                    Pos2::new(full_rect.left(), content_top),
                    Vec2::new(full_rect.width(), REMINDER_BAR_HEIGHT),
                );
                content_top = rem_rect.bottom();
                render_reminder_strip(
                    ctx,
                    ui,
                    rem_rect,
                    note,
                    panels.reminder_draft,
                    panels.reminder_error,
                    panels.reminder_editor_open,
                    bg_color,
                    text_color,
                    border_color,
                    &mut actions,
                );
            }

            // 2d. Inline App-Pin Strip
            if *panels.app_pin_editor_open {
                let app_rect = Rect::from_min_size(
                    Pos2::new(full_rect.left(), content_top),
                    Vec2::new(full_rect.width(), APP_PIN_BAR_HEIGHT),
                );
                content_top = app_rect.bottom();
                render_app_pin_strip(
                    ctx,
                    ui,
                    app_rect,
                    note,
                    panels.app_pin_draft,
                    panels.app_pin_editor_open,
                    bg_color,
                    text_color,
                    border_color,
                    &mut actions,
                );
            }

            // 3. Note Body Editor (WYSIWYG Rich Text + Images) & Privacy Blur
            let toolbar_rect = Rect::from_min_max(
                Pos2::new(
                    full_rect.left() + 1.0,
                    (full_rect.bottom() - TOOLBAR_HEIGHT).max(content_top),
                ),
                Pos2::new(full_rect.right() - 1.0, full_rect.bottom() - 1.0),
            );
            let body_rect = Rect::from_min_max(
                Pos2::new(full_rect.left(), content_top),
                Pos2::new(full_rect.right(), toolbar_rect.top()),
            )
            .shrink(10.0);

            let pointer_inside = ctx.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|pos| full_rect.contains(pos))
            });
            let is_blurred_now = note.is_privacy_blur && !pointer_inside;

            // Detect Ctrl+V & dropped image files when editable and not hidden behind privacy blur.
            let mut is_hovering_files = false;
            if !note.is_locked && !is_blurred_now {
                if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::V)) {
                    actions.paste_image_requested = true;
                }
                let (dropped, hovering) =
                    ctx.input(|i| (i.raw.dropped_files.clone(), !i.raw.hovered_files.is_empty()));
                is_hovering_files = hovering;
                for file in dropped {
                    if let Some(path) = file.path
                        && is_supported_image_extension(&path)
                    {
                        actions.dropped_images.push(DroppedImageInput::Path(path));
                    } else if let Some(bytes) = file.bytes {
                        actions
                            .dropped_images
                            .push(DroppedImageInput::Bytes(bytes.to_vec()));
                    }
                }
            }

            // Ctrl + Mouse Wheel over note body adjusts per-note font size.
            let body_ctrl_scroll = ctx.input(|i| {
                if !is_blurred_now
                    && i.modifiers.ctrl
                    && i.pointer
                        .hover_pos()
                        .is_some_and(|pos| body_rect.contains(pos))
                {
                    i.raw_scroll_delta.y
                } else {
                    0.0
                }
            });
            if body_ctrl_scroll.abs() > 0.0 {
                let next_size = step_font_size(note.font_size, body_ctrl_scroll);
                if (next_size - note.font_size).abs() > f32::EPSILON {
                    note.font_size = next_size;
                    actions.changed = true;
                }
            }

            let font_size = clamp_font_size(note.font_size);
            let editor_id = ui.id().with(("note_body_editor", &note.id));
            let editor_focused = ctx.memory(|m| m.has_focus(editor_id));
            if !note.is_locked
                && !is_blurred_now
                && editor_focused
                && let Some(shortcut_kind) = consume_formatting_shortcut(ctx)
            {
                apply_format_toggle(
                    ctx,
                    editor_id,
                    note,
                    panels.editor_state,
                    shortcut_kind,
                    &mut actions,
                );
            }

            if is_blurred_now {
                render_privacy_blur_overlay(ui, body_rect, bg_color, text_color);
            } else {
                ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                    let visuals = ui.visuals_mut();
                    visuals.extreme_bg_color = Color32::TRANSPARENT;
                    visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
                    visuals.widgets.hovered.bg_fill = Color32::TRANSPARENT;
                    visuals.widgets.active.bg_fill = Color32::TRANSPARENT;

                    let has_checklist_section = *panels.checklist_open || !note.checklist.is_empty();
                    let has_images = !note.images.is_empty();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let min_rows_height = if has_checklist_section || has_images {
                                56.0
                            } else {
                                ui.available_height().max(70.0)
                            };

                            let style_runs_snapshot = note.style_runs.clone();
                            let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                                let job = build_rich_layout_job(
                                    text,
                                    &style_runs_snapshot,
                                    wrap_width,
                                    text_color,
                                    font_size,
                                    font_caps,
                                );
                                ui.fonts(|f| f.layout_job(job))
                            };

                            if note.is_locked {
                                let mut ro_content = note.content.as_str();
                                egui::TextEdit::multiline(&mut ro_content)
                                    .id(editor_id)
                                    .frame(false)
                                    .desired_width(f32::INFINITY)
                                    .min_size(Vec2::new(ui.available_width(), min_rows_height))
                                    .layouter(&mut layouter)
                                    .hint_text(
                                        RichText::new("Catatan terkunci (Read-Only)")
                                            .size(font_size)
                                            .color(text_color.gamma_multiply(0.45)),
                                    )
                                    .show(ui);
                            } else {
                                let old_content = note.content.clone();
                                let output = egui::TextEdit::multiline(&mut note.content)
                                    .id(editor_id)
                                    .frame(false)
                                    .desired_width(f32::INFINITY)
                                    .min_size(Vec2::new(ui.available_width(), min_rows_height))
                                    .layouter(&mut layouter)
                                    .hint_text(
                                        RichText::new("Tulis catatan di sini...")
                                            .size(font_size)
                                            .color(text_color.gamma_multiply(0.45)),
                                    )
                                    .show(ui);

                                if output.response.changed() {
                                    sync_style_runs_for_edit(
                                        &mut note.style_runs,
                                        &old_content,
                                        &note.content,
                                        panels.editor_state.active_style,
                                    );
                                    actions.changed = true;
                                }

                                if let Some(cursor_range) = output.cursor_range {
                                    let range = cursor_range.as_sorted_char_range();
                                    panels.editor_state.last_selection = Some((range.start, range.end));
                                    if range.start < range.end {
                                        panels.editor_state.last_caret = None;
                                        panels.editor_state.manual_style_override = false;
                                        panels.editor_state.active_style = TextStyleFlags {
                                            bold: is_style_active_on_range(
                                                &note.style_runs,
                                                range.start,
                                                range.end,
                                                StyleKind::Bold,
                                            ),
                                            italic: is_style_active_on_range(
                                                &note.style_runs,
                                                range.start,
                                                range.end,
                                                StyleKind::Italic,
                                            ),
                                            underline: is_style_active_on_range(
                                                &note.style_runs,
                                                range.start,
                                                range.end,
                                                StyleKind::Underline,
                                            ),
                                            strikethrough: is_style_active_on_range(
                                                &note.style_runs,
                                                range.start,
                                                range.end,
                                                StyleKind::Strikethrough,
                                            ),
                                        };
                                    } else if panels.editor_state.last_caret != Some(range.start) {
                                        panels.editor_state.last_caret = Some(range.start);
                                        panels.editor_state.manual_style_override = false;
                                        panels.editor_state.active_style = if range.start > 0 {
                                            style_at_char(&note.style_runs, range.start - 1)
                                        } else {
                                            TextStyleFlags::default()
                                        };
                                    }
                                }
                            }

                            if has_images {
                                render_note_images(
                                    ui,
                                    note,
                                    panels.loaded_textures,
                                    text_color,
                                    border_color,
                                    &mut actions,
                                );
                            }

                            if has_checklist_section
                                && render_checklist_section(
                                    ctx,
                                    ui,
                                    note,
                                    panels.checklist_draft,
                                    text_color,
                                    border_color,
                                )
                            {
                                actions.changed = true;
                            }
                        });
                });

                if is_hovering_files {
                    ui.painter().rect_filled(
                        body_rect,
                        CornerRadius::same(6),
                        bg_color.gamma_multiply(0.92),
                    );
                    ui.painter().rect_stroke(
                        body_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.5_f32, text_color.gamma_multiply(0.55)),
                        egui::StrokeKind::Inside,
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new("Lepas gambar untuk menempel...")
                                    .size(12.5)
                                    .strong()
                                    .color(text_color),
                            );
                        });
                    });
                }
            }

            // 4. Bottom Formatting & Utility Toolbar
            render_bottom_toolbar(
                ctx,
                ui,
                toolbar_rect,
                editor_id,
                note,
                &mut panels,
                bg_color,
                header_color,
                text_color,
                border_color,
                &mut actions,
            );
        });

    if let Some(before) = before
        && actions.changed
    {
        panels.editor_state.history.record(before, note);
    }
    actions
}

fn apply_history_shortcuts(ctx: &egui::Context, note: &mut Note, history: &mut NoteHistory) -> bool {
    ctx.input_mut(|i| {
        if !i.focused {
            return false;
        }
        let mut changed = false;
        i.events.retain(|event| {
            let egui::Event::Key { key, modifiers, pressed: true, .. } = event else {
                return true;
            };
            let command = modifiers.matches_exact(Modifiers::COMMAND);
            let redo = (*key == Key::Y && command)
                || (*key == Key::Z && modifiers.matches_exact(Modifiers::COMMAND | Modifiers::SHIFT));
            if redo || (*key == Key::Z && command) {
                changed |= history.step(note, redo);
                return false;
            }
            true
        });
        changed
    })
}

fn consume_formatting_shortcut(ctx: &egui::Context) -> Option<StyleKind> {
    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::X) {
            Some(StyleKind::Strikethrough)
        } else if i.consume_key(Modifiers::CTRL, Key::B) {
            Some(StyleKind::Bold)
        } else if i.consume_key(Modifiers::CTRL, Key::I) {
            Some(StyleKind::Italic)
        } else if i.consume_key(Modifiers::CTRL, Key::U) {
            Some(StyleKind::Underline)
        } else {
            None
        }
    })
}

fn apply_format_toggle(
    ctx: &egui::Context,
    editor_id: egui::Id,
    note: &mut Note,
    editor_state: &mut EditorFormatState,
    kind: StyleKind,
    actions: &mut NoteWindowActions,
) {
    let char_len = note.content.chars().count();
    if let Some((start, end)) = editor_state.last_selection
        && start < end
        && end <= char_len
    {
        let enabled = toggle_style_on_range(&mut note.style_runs, char_len, start, end, kind);
        editor_state.active_style.set(kind, enabled);
        editor_state.manual_style_override = false;
        actions.changed = true;

        // Preserve focus & selection range across toolbar clicks so multiple formats stack easily.
        ctx.memory_mut(|m| m.request_focus(editor_id));
        if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, editor_id) {
            let ccursor_range = egui::text::CCursorRange::two(
                egui::text::CCursor::new(start),
                egui::text::CCursor::new(end),
            );
            state.cursor.set_char_range(Some(ccursor_range));
            state.store(ctx, editor_id);
        }
    } else {
        editor_state.active_style.toggle(kind);
        editor_state.manual_style_override = true;
        ctx.memory_mut(|m| m.request_focus(editor_id));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tag_strip(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    tag_rect: Rect,
    note: &mut Note,
    tag_draft: &mut String,
    bg_color: Color32,
    text_color: Color32,
    border_color: Color32,
    actions: &mut NoteWindowActions,
) {
    ui.painter()
        .rect_filled(tag_rect, 0.0, darken(bg_color, 0.06));
    ui.painter().line_segment(
        [
            Pos2::new(tag_rect.left(), tag_rect.bottom()),
            Pos2::new(tag_rect.right(), tag_rect.bottom()),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.5)),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(tag_rect), |ui| {
        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            let mut remove_tag: Option<String> = None;
            egui::ScrollArea::horizontal()
                .id_salt(("note_tags_scroll", &note.id))
                .max_width((tag_rect.width() - 115.0).max(40.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if note.tags.is_empty() {
                            ui.label(
                                RichText::new("Belum ada tag")
                                    .size(10.5)
                                    .color(text_color.gamma_multiply(0.55)),
                            );
                        } else {
                            for tag in &note.tags {
                                egui::Frame::new()
                                    .fill(text_color.gamma_multiply(0.1))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("#{tag}"))
                                                    .size(10.5)
                                                    .color(text_color),
                                            );
                                            if !note.is_locked
                                                && ui
                                                    .add(
                                                        egui::Label::new(
                                                            RichText::new("×")
                                                                .size(10.5)
                                                                .color(text_color.gamma_multiply(0.65)),
                                                        )
                                                        .sense(Sense::click()),
                                                    )
                                                    .on_hover_text("Hapus tag")
                                                    .clicked()
                                            {
                                                remove_tag = Some(tag.clone());
                                            }
                                        });
                                    });
                            }
                        }
                    });
                });

            if let Some(tag) = remove_tag
                && note.remove_tag(&tag)
            {
                actions.changed = true;
            }

            if !note.is_locked {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    let add_clicked = paint_add_button(ui, text_color).clicked();
                    let draft_resp = ui.add_sized(
                        [76.0, 18.0],
                        egui::TextEdit::singleline(tag_draft)
                            .frame(false)
                            .text_color(text_color)
                            .hint_text(
                                RichText::new("+ tag...")
                                    .size(10.5)
                                    .color(text_color.gamma_multiply(0.5)),
                            ),
                    );
                    let enter_submitted =
                        draft_resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                    if (enter_submitted || add_clicked) && !tag_draft.trim().is_empty() {
                        if note.add_tag(tag_draft) {
                            actions.changed = true;
                        }
                        tag_draft.clear();
                        if enter_submitted {
                            draft_resp.request_focus();
                        }
                    }
                });
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_reminder_strip(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    rem_rect: Rect,
    note: &mut Note,
    reminder_draft: &mut String,
    reminder_error: &mut Option<String>,
    reminder_editor_open: &mut bool,
    bg_color: Color32,
    text_color: Color32,
    border_color: Color32,
    actions: &mut NoteWindowActions,
) {
    ui.painter()
        .rect_filled(rem_rect, 0.0, darken(bg_color, 0.06));
    ui.painter().line_segment(
        [
            Pos2::new(rem_rect.left(), rem_rect.bottom()),
            Pos2::new(rem_rect.right(), rem_rect.bottom()),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.5)),
    );

    ui.scope_builder(
        egui::UiBuilder::new().max_rect(rem_rect.shrink2(Vec2::new(8.0, 3.0))),
        |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if let Some(rfc3339) = &note.reminder_at {
                        let label = format_reminder_local(rfc3339)
                            .unwrap_or_else(|| rfc3339.clone());
                        ui.label(
                            RichText::new(format!("Pengingat: {label}"))
                                .size(10.5)
                                .strong()
                                .color(text_color),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Hapus")
                                        .size(10.0)
                                        .color(Color32::from_rgb(198, 40, 40)),
                                )
                                .min_size(Vec2::new(42.0, 18.0)),
                            )
                            .clicked()
                        {
                            note.reminder_at = None;
                            *reminder_error = None;
                            actions.changed = true;
                        }
                    } else {
                        for (lbl, mins) in [
                            ("+10m", 10_i64),
                            ("+30m", 30_i64),
                            ("+1j", 60_i64),
                            ("+1h", 1440_i64),
                        ] {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(lbl).size(10.0).color(text_color),
                                    )
                                    .min_size(Vec2::new(36.0, 18.0)),
                                )
                                .clicked()
                            {
                                note.reminder_at = Some(reminder_in_minutes(mins));
                                *reminder_error = None;
                                *reminder_editor_open = false;
                                actions.changed = true;
                            }
                        }
                    }
                });

                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 44.0).max(60.0);
                    let resp = ui.add_sized(
                        [input_w, 18.0],
                        egui::TextEdit::singleline(reminder_draft)
                            .frame(false)
                            .text_color(text_color)
                            .hint_text(
                                RichText::new("HH:MM / YYYY-MM-DD HH:MM")
                                    .size(10.0)
                                    .color(text_color.gamma_multiply(0.5)),
                            ),
                    );
                    if resp.changed() {
                        *reminder_error = None;
                    }
                    let enter_submitted =
                        resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                    let set_clicked = ui
                        .add(
                            egui::Button::new(RichText::new("Set").size(10.0).color(text_color))
                                .min_size(Vec2::new(34.0, 18.0)),
                        )
                        .clicked();
                    if enter_submitted || set_clicked {
                        match parse_local_reminder_input(reminder_draft) {
                            Ok(rfc) => {
                                note.reminder_at = Some(rfc);
                                reminder_draft.clear();
                                *reminder_error = None;
                                *reminder_editor_open = false;
                                actions.changed = true;
                            }
                            Err(err) => {
                                *reminder_error = Some(err);
                            }
                        }
                    }
                });

                if let Some(err) = reminder_error {
                    ui.label(
                        RichText::new(err.as_str())
                            .size(9.5)
                            .color(Color32::from_rgb(198, 40, 40)),
                    );
                }
            });
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn render_app_pin_strip(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    app_rect: Rect,
    note: &mut Note,
    app_pin_draft: &mut String,
    app_pin_editor_open: &mut bool,
    bg_color: Color32,
    text_color: Color32,
    border_color: Color32,
    actions: &mut NoteWindowActions,
) {
    ui.painter()
        .rect_filled(app_rect, 0.0, darken(bg_color, 0.06));
    ui.painter().line_segment(
        [
            Pos2::new(app_rect.left(), app_rect.bottom()),
            Pos2::new(app_rect.right(), app_rect.bottom()),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.5)),
    );

    ui.scope_builder(
        egui::UiBuilder::new().max_rect(app_rect.shrink2(Vec2::new(8.0, 3.0))),
        |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if let Some(proc_name) = &note.pinned_process {
                        ui.label(
                            RichText::new(format!("Aplikasi: {proc_name}"))
                                .size(10.5)
                                .strong()
                                .color(text_color),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Hapus")
                                        .size(10.0)
                                        .color(Color32::from_rgb(198, 40, 40)),
                                )
                                .min_size(Vec2::new(42.0, 18.0)),
                            )
                            .clicked()
                        {
                            note.set_pinned_process(None);
                            actions.changed = true;
                        }
                    } else {
                        for preset in ["code.exe", "chrome.exe", "msedge.exe", "notepad.exe"] {
                            let short = preset.trim_end_matches(".exe");
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(short).size(9.8).color(text_color),
                                    )
                                    .min_size(Vec2::new(38.0, 18.0)),
                                )
                                .clicked()
                            {
                                note.set_pinned_process(Some(preset));
                                *app_pin_editor_open = false;
                                actions.changed = true;
                            }
                        }
                    }
                });

                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 44.0).max(60.0);
                    let resp = ui.add_sized(
                        [input_w, 18.0],
                        egui::TextEdit::singleline(app_pin_draft)
                            .frame(false)
                            .text_color(text_color)
                            .hint_text(
                                RichText::new("Nama proses (mis. code.exe)")
                                    .size(10.0)
                                    .color(text_color.gamma_multiply(0.5)),
                            ),
                    );
                    let enter_submitted =
                        resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                    let set_clicked = ui
                        .add(
                            egui::Button::new(RichText::new("Set").size(10.0).color(text_color))
                                .min_size(Vec2::new(34.0, 18.0)),
                        )
                        .clicked();
                    if (enter_submitted || set_clicked) && !app_pin_draft.trim().is_empty() {
                        note.set_pinned_process(Some(app_pin_draft));
                        app_pin_draft.clear();
                        *app_pin_editor_open = false;
                        actions.changed = true;
                    }
                });
            });
        },
    );
}

fn render_privacy_blur_overlay(
    ui: &mut egui::Ui,
    body_rect: Rect,
    bg_color: Color32,
    text_color: Color32,
) {
    let mask_fill = darken(bg_color, 0.05);
    ui.painter()
        .rect_filled(body_rect, CornerRadius::same(6), mask_fill);

    // Subtle simulated blurred text lines
    let mut y = body_rect.top() + 14.0;
    let bar_widths = [0.85_f32, 0.68, 0.90, 0.55];
    for frac in bar_widths {
        if y + 10.0 > body_rect.bottom() - 28.0 {
            break;
        }
        let w = ((body_rect.width() - 28.0) * frac).max(24.0);
        let bar = Rect::from_min_size(Pos2::new(body_rect.left() + 14.0, y), Vec2::new(w, 8.0));
        ui.painter().rect_filled(
            bar,
            CornerRadius::same(4),
            text_color.gamma_multiply(0.11),
        );
        y += 18.0;
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("Mode Privasi — arahkan kursor untuk melihat")
                    .size(11.5)
                    .color(text_color.gamma_multiply(0.65)),
            );
        });
    });
}

fn render_note_images(
    ui: &mut egui::Ui,
    note: &Note,
    loaded_textures: &HashMap<String, egui::TextureHandle>,
    text_color: Color32,
    border_color: Color32,
    actions: &mut NoteWindowActions,
) {
    ui.add_space(6.0);
    let max_w = ui.available_width().max(80.0);
    for rel_path in &note.images {
        if let Some(tex) = loaded_textures.get(rel_path) {
            let tex_size = tex.size_vec2();
            if tex_size.x > 0.0 && tex_size.y > 0.0 {
                let scale = (max_w / tex_size.x).min(180.0 / tex_size.y).min(1.0);
                let disp = tex_size * scale;
                let (slot_rect, _) = ui.allocate_exact_size(disp, Sense::hover());
                let img_rect = slot_rect;
                ui.painter().image(
                    tex.id(),
                    img_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.painter().rect_stroke(
                    img_rect,
                    CornerRadius::same(4),
                    Stroke::new(1.0_f32, border_color.gamma_multiply(0.5)),
                    egui::StrokeKind::Inside,
                );

                if !note.is_locked {
                    let btn_rect = Rect::from_min_size(
                        Pos2::new(img_rect.right() - 18.0, img_rect.top() + 3.0),
                        Vec2::splat(15.0),
                    );
                    let resp = ui
                        .interact(
                            btn_rect,
                            ui.id().with(("del_img", &note.id, rel_path)),
                            Sense::click(),
                        )
                        .on_hover_text("Hapus gambar");
                    ui.painter().rect_filled(
                        btn_rect,
                        CornerRadius::same(3),
                        Color32::from_rgba_unmultiplied(
                            0,
                            0,
                            0,
                            if resp.hovered() { 190 } else { 130 },
                        ),
                    );
                    let c = btn_rect.center();
                    let s = Stroke::new(1.3_f32, Color32::WHITE);
                    ui.painter()
                        .line_segment([Pos2::new(c.x - 3.0, c.y - 3.0), Pos2::new(c.x + 3.0, c.y + 3.0)], s);
                    ui.painter()
                        .line_segment([Pos2::new(c.x - 3.0, c.y + 3.0), Pos2::new(c.x + 3.0, c.y - 3.0)], s);
                    if resp.clicked() {
                        actions.remove_image = Some(rel_path.clone());
                    }
                }
            }
        } else {
            ui.label(
                RichText::new(format!("[Gambar tidak ditemukan: {rel_path}]"))
                    .size(10.5)
                    .color(text_color.gamma_multiply(0.55)),
            );
        }
        ui.add_space(4.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_bottom_toolbar(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    toolbar_rect: Rect,
    editor_id: egui::Id,
    note: &mut Note,
    panels: &mut NoteUiPanels<'_>,
    bg_color: Color32,
    header_color: Color32,
    text_color: Color32,
    border_color: Color32,
    actions: &mut NoteWindowActions,
) {
    ui.painter()
        .rect_filled(toolbar_rect, 0.0, darken(bg_color, 0.04));
    ui.painter().line_segment(
        [
            Pos2::new(toolbar_rect.left(), toolbar_rect.top()),
            Pos2::new(toolbar_rect.right(), toolbar_rect.top()),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.45)),
    );

    ui.scope_builder(egui::UiBuilder::new().max_rect(toolbar_rect), |ui| {
        ui.horizontal_centered(|ui| {
            ui.add_space(6.0);
            let buttons = [
                (StyleKind::Bold, "B", "Bold (Ctrl+B)"),
                (StyleKind::Italic, "I", "Italic (Ctrl+I)"),
                (StyleKind::Underline, "U", "Underline (Ctrl+U)"),
                (
                    StyleKind::Strikethrough,
                    "S",
                    "Strikethrough (Ctrl+Shift+X)",
                ),
            ];

            for (kind, label, tooltip) in buttons {
                let is_active = panels.editor_state.active_style.get(kind);
                let resp = paint_format_button(
                    ui,
                    kind,
                    label,
                    if note.is_locked {
                        "Terkunci (Read-Only)"
                    } else {
                        tooltip
                    },
                    is_active,
                    note.is_locked,
                    header_color,
                    text_color,
                );
                if !note.is_locked && resp.clicked() {
                    apply_format_toggle(
                        ctx,
                        editor_id,
                        note,
                        panels.editor_state,
                        kind,
                        actions,
                    );
                }
                ui.add_space(1.0);
            }

            paint_toolbar_divider(ui, border_color);

            let current_px = clamp_font_size(note.font_size) as u8;
            if paint_tiny_text_button(
                ui,
                "A-",
                &format!("Perkecil teks ({current_px} px, Ctrl+Scroll)"),
                false,
                header_color,
                text_color,
            )
            .clicked()
            {
                let next = step_font_size(note.font_size, -1.0);
                if (next - note.font_size).abs() > f32::EPSILON {
                    note.font_size = next;
                    actions.changed = true;
                }
            }
            if paint_tiny_text_button(
                ui,
                "A+",
                &format!("Perbesar teks ({current_px} px, Ctrl+Scroll)"),
                false,
                header_color,
                text_color,
            )
            .clicked()
            {
                let next = step_font_size(note.font_size, 1.0);
                if (next - note.font_size).abs() > f32::EPSILON {
                    note.font_size = next;
                    actions.changed = true;
                }
            }

            paint_toolbar_divider(ui, border_color);

            if paint_checklist_button(
                ui,
                *panels.checklist_open || !note.checklist.is_empty(),
                header_color,
                text_color,
            )
            .clicked()
            {
                *panels.checklist_open = !*panels.checklist_open;
            }

            let tag_tooltip = if note.tags.is_empty() {
                String::from("Tag catatan")
            } else {
                let joined: Vec<String> = note.tags.iter().map(|t| format!("#{t}")).collect();
                format!("Tag: {}", joined.join(", "))
            };
            if paint_tiny_text_button(
                ui,
                "#",
                &tag_tooltip,
                *panels.tag_editor_open || !note.tags.is_empty(),
                header_color,
                text_color,
            )
            .clicked()
            {
                let next = !*panels.tag_editor_open;
                *panels.tag_editor_open = next;
                if next {
                    *panels.theme_picker_open = false;
                    *panels.reminder_editor_open = false;
                    *panels.app_pin_editor_open = false;
                }
            }

            let rem_tooltip = note
                .reminder_at
                .as_deref()
                .and_then(format_reminder_local)
                .map(|s| format!("Pengingat: {s}"))
                .unwrap_or_else(|| String::from("Atur pengingat (alarm)"));
            if paint_bell_button(
                ui,
                *panels.reminder_editor_open || note.reminder_at.is_some(),
                &rem_tooltip,
                header_color,
                text_color,
            )
            .clicked()
            {
                let next = !*panels.reminder_editor_open;
                *panels.reminder_editor_open = next;
                if next {
                    *panels.theme_picker_open = false;
                    *panels.tag_editor_open = false;
                    *panels.app_pin_editor_open = false;
                    *panels.reminder_error = None;
                }
            }

            let blur_tooltip = if note.is_privacy_blur {
                "Privacy Blur aktif (hover untuk lihat) — klik untuk matikan"
            } else {
                "Privacy Blur (kaburkan isi saat kursor keluar)"
            };
            if paint_eye_button(
                ui,
                note.is_privacy_blur,
                blur_tooltip,
                header_color,
                text_color,
            )
            .clicked()
            {
                actions.toggle_privacy_blur = true;
            }

            let app_tooltip = note
                .pinned_process
                .as_deref()
                .map(|p| format!("Disematkan ke aplikasi: {p}"))
                .unwrap_or_else(|| String::from("Sematkan catatan ke aplikasi tertentu"));
            if paint_tiny_text_button(
                ui,
                "@",
                &app_tooltip,
                *panels.app_pin_editor_open || note.pinned_process.is_some(),
                header_color,
                text_color,
            )
            .clicked()
            {
                let next = !*panels.app_pin_editor_open;
                *panels.app_pin_editor_open = next;
                if next {
                    *panels.theme_picker_open = false;
                    *panels.tag_editor_open = false;
                    *panels.reminder_editor_open = false;
                }
            }

            if panels.show_word_count {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    let (words, chars) = count_words_and_chars(&note.content, &note.checklist);
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new(format!("{words}k · {chars}kr"))
                                    .size(9.8)
                                    .color(text_color.gamma_multiply(0.58)),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text("Jumlah kata & karakter (klik untuk sembunyikan)")
                        .clicked()
                    {
                        actions.toggle_word_count = true;
                    }
                });
            }
        });
    });
}

fn paint_toolbar_divider(ui: &mut egui::Ui, border_color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(5.0, 14.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top()),
            Pos2::new(rect.center().x, rect.bottom()),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.45)),
    );
}

fn paint_tiny_text_button(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
    is_active: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let width = if label.len() > 1 { 21.0 } else { 18.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if is_active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            darken(header_color, 0.14).gamma_multiply(0.7),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let fg = if is_active {
        text_color
    } else {
        text_color.gamma_multiply(0.72)
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.centered_and_justified(|ui| {
            ui.add(egui::Label::new(RichText::new(label).size(10.8).color(fg)).selectable(false));
        });
    });

    resp
}

#[allow(clippy::too_many_arguments)]
fn paint_format_button(
    ui: &mut egui::Ui,
    kind: StyleKind,
    label: &str,
    tooltip: &str,
    is_active: bool,
    disabled: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if is_active && !disabled {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            darken(header_color, 0.14).gamma_multiply(0.7),
        );
    } else if resp.hovered() && !disabled {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let fg = if disabled {
        text_color.gamma_multiply(0.32)
    } else if is_active {
        text_color
    } else {
        text_color.gamma_multiply(0.72)
    };
    let mut rt = RichText::new(label).size(12.0).color(fg);
    match kind {
        StyleKind::Bold => rt = rt.strong(),
        StyleKind::Italic => rt = rt.italics(),
        StyleKind::Underline => rt = rt.underline(),
        StyleKind::Strikethrough => rt = rt.strikethrough(),
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.centered_and_justified(|ui| {
            ui.add(egui::Label::new(rt).selectable(false));
        });
    });

    resp
}

fn render_checklist_section(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    note: &mut Note,
    checklist_draft: &mut String,
    text_color: Color32,
    border_color: Color32,
) -> bool {
    let mut changed = false;

    ui.add_space(6.0);
    let divider_y = ui.cursor().top();
    let available_w = ui.available_width();
    ui.painter().line_segment(
        [
            Pos2::new(ui.cursor().left(), divider_y),
            Pos2::new(ui.cursor().left() + available_w, divider_y),
        ],
        Stroke::new(1.0_f32, border_color.gamma_multiply(0.45)),
    );
    ui.add_space(6.0);

    note.checklist.sort_by_key(|item| item.sort_order);

    let done_count = note.checklist.iter().filter(|i| i.is_checked).count();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Checklist")
                .size(11.5)
                .strong()
                .color(text_color.gamma_multiply(0.75)),
        );
        if !note.checklist.is_empty() {
            ui.label(
                RichText::new(format!("{done_count}/{}", note.checklist.len()))
                    .size(11.0)
                    .color(text_color.gamma_multiply(0.6)),
            );
        }
    });
    ui.add_space(3.0);

    let mut remove_item_id: Option<String> = None;
    let is_locked = note.is_locked;
    for item in &mut note.checklist {
        ui.horizontal(|ui| {
            let check_resp = paint_checkbox(ui, item.is_checked, text_color);
            if !is_locked && check_resp.clicked() {
                item.is_checked = !item.is_checked;
                changed = true;
            }

            let label_width = (ui.available_width() - 22.0).max(40.0);
            if is_locked || item.is_checked {
                let mut rt = RichText::new(&item.label).color(if item.is_checked {
                    text_color.gamma_multiply(0.5)
                } else {
                    text_color
                });
                if item.is_checked {
                    rt = rt.strikethrough();
                }
                let lbl_resp = ui.add_sized(
                    [label_width, 18.0],
                    egui::Label::new(rt).sense(if is_locked { Sense::hover() } else { Sense::click() }),
                );
                if !is_locked && lbl_resp.clicked() {
                    item.is_checked = false;
                    changed = true;
                }
            } else {
                let edit_resp = ui.add_sized(
                    [label_width, 18.0],
                    egui::TextEdit::singleline(&mut item.label)
                        .frame(false)
                        .text_color(text_color),
                );
                if edit_resp.changed() {
                    changed = true;
                }
            }

            if !is_locked && paint_tiny_remove_button(ui, text_color).clicked() {
                remove_item_id = Some(item.id.clone());
            }
        });
    }

    if !is_locked
        && let Some(id) = remove_item_id
        && note.remove_checklist_item(&id)
    {
        changed = true;
    }

    if !is_locked {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let draft_width = (ui.available_width() - 24.0).max(50.0);
            let draft_resp = ui.add_sized(
                [draft_width, 20.0],
                egui::TextEdit::singleline(checklist_draft)
                    .frame(false)
                    .text_color(text_color)
                    .hint_text(
                        RichText::new("Tambah tugas... (Enter)")
                            .color(text_color.gamma_multiply(0.45)),
                    ),
            );

            let enter_submitted =
                draft_resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
            let add_clicked = paint_add_button(ui, text_color).clicked();

            if (enter_submitted || add_clicked) && !checklist_draft.trim().is_empty() {
                let label = checklist_draft.trim().to_owned();
                note.add_checklist_item(label);
                checklist_draft.clear();
                if enter_submitted {
                    draft_resp.request_focus();
                }
                changed = true;
            }
        });
    }

    changed
}

fn next_theme_id(themes: &[NoteTheme], current_id: &str) -> Option<String> {
    if themes.is_empty() {
        return None;
    }
    let idx = themes
        .iter()
        .position(|t| t.id == current_id)
        .map(|i| (i + 1) % themes.len())
        .unwrap_or(0);
    Some(themes[idx].id.clone())
}

pub(crate) fn paint_drag_grip(ui: &mut egui::Ui, text_color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
    let dot_color = text_color.gamma_multiply(0.45);
    for col in 0..2 {
        for row in 0..3 {
            let x = rect.left() + 1.5 + col as f32 * 4.0;
            let y = rect.top() + 2.5 + row as f32 * 4.5;
            ui.painter().circle_filled(Pos2::new(x, y), 1.1, dot_color);
        }
    }
}

fn paint_copy_button(
    ui: &mut egui::Ui,
    copied_recently: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    if copied_recently {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(52.0, 20.0), Sense::click());
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(46, 125, 50, 42),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.centered_and_justified(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new("Tersalin!")
                            .size(10.0)
                            .strong()
                            .color(Color32::from_rgb(27, 94, 32)),
                    )
                    .selectable(false),
                );
            });
        });
        return resp;
    }

    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text("Salin isi catatan ke clipboard");

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), darken(header_color, 0.14));
    }

    let c = rect.center();
    let stroke = Stroke::new(1.25_f32, text_color.gamma_multiply(0.75));
    // Back sheet
    ui.painter().rect_stroke(
        Rect::from_min_max(Pos2::new(c.x - 1.5, c.y - 5.0), Pos2::new(c.x + 4.5, c.y + 2.5)),
        CornerRadius::same(1),
        stroke,
        egui::StrokeKind::Inside,
    );
    // Front sheet
    ui.painter().rect_filled(
        Rect::from_min_max(Pos2::new(c.x - 4.5, c.y - 2.0), Pos2::new(c.x + 1.5, c.y + 5.0)),
        CornerRadius::same(1),
        header_color,
    );
    ui.painter().rect_stroke(
        Rect::from_min_max(Pos2::new(c.x - 4.5, c.y - 2.0), Pos2::new(c.x + 1.5, c.y + 5.0)),
        CornerRadius::same(1),
        stroke,
        egui::StrokeKind::Inside,
    );

    resp
}

fn paint_lock_button(
    ui: &mut egui::Ui,
    is_locked: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text(if is_locked {
        "Terkunci (Read-Only) — klik untuk buka"
    } else {
        "Kunci catatan (Read-Only)"
    });

    if is_locked {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), darken(header_color, 0.22));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let fg = if is_locked {
        text_color
    } else {
        text_color.gamma_multiply(0.68)
    };
    let stroke = Stroke::new(1.3_f32, fg);
    let body_rect =
        Rect::from_min_max(Pos2::new(c.x - 4.0, c.y - 0.5), Pos2::new(c.x + 4.0, c.y + 5.0));

    if is_locked {
        ui.painter()
            .rect_filled(body_rect, CornerRadius::same(1), fg);
    } else {
        ui.painter().rect_stroke(
            body_rect,
            CornerRadius::same(1),
            stroke,
            egui::StrokeKind::Inside,
        );
    }

    // Padlock shackle (closed when locked, lifted/offset when unlocked)
    let left_x = c.x - 2.3;
    let right_x = c.x + 2.3;
    let top_y = c.y - 4.8;
    let shackle_bottom = c.y - 0.5;
    ui.painter()
        .line_segment([Pos2::new(left_x, top_y), Pos2::new(left_x, shackle_bottom)], stroke);
    ui.painter()
        .line_segment([Pos2::new(left_x, top_y), Pos2::new(right_x, top_y)], stroke);
    if is_locked {
        ui.painter()
            .line_segment([Pos2::new(right_x, top_y), Pos2::new(right_x, shackle_bottom)], stroke);
    } else {
        ui.painter()
            .line_segment([Pos2::new(right_x, top_y), Pos2::new(right_x, c.y - 2.2)], stroke);
    }

    resp
}

fn paint_bell_button(
    ui: &mut egui::Ui,
    is_active: bool,
    tooltip: &str,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if is_active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            darken(header_color, 0.14).gamma_multiply(0.7),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let fg = if is_active {
        text_color
    } else {
        text_color.gamma_multiply(0.72)
    };
    let stroke = Stroke::new(1.3_f32, fg);
    // Bell dome & brim
    ui.painter()
        .line_segment([Pos2::new(c.x - 3.5, c.y + 2.5), Pos2::new(c.x + 3.5, c.y + 2.5)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x - 3.0, c.y + 2.5), Pos2::new(c.x - 2.2, c.y - 3.0)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x + 3.0, c.y + 2.5), Pos2::new(c.x + 2.2, c.y - 3.0)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x - 2.2, c.y - 3.0), Pos2::new(c.x + 2.2, c.y - 3.0)], stroke);
    ui.painter()
        .circle_filled(Pos2::new(c.x, c.y + 4.2), 1.1, fg);

    resp
}

fn paint_eye_button(
    ui: &mut egui::Ui,
    is_active: bool,
    tooltip: &str,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if is_active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            darken(header_color, 0.14).gamma_multiply(0.7),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let fg = if is_active {
        text_color
    } else {
        text_color.gamma_multiply(0.72)
    };
    let stroke = Stroke::new(1.3_f32, fg);
    // Eye diamond outline + pupil + optional slash when active
    ui.painter()
        .line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x, c.y - 3.2)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y - 3.2), Pos2::new(c.x + 5.0, c.y)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x + 5.0, c.y), Pos2::new(c.x, c.y + 3.2)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y + 3.2), Pos2::new(c.x - 5.0, c.y)], stroke);
    ui.painter().circle_filled(c, 1.5, fg);
    if is_active {
        ui.painter()
            .line_segment([Pos2::new(c.x - 4.5, c.y + 4.0), Pos2::new(c.x + 4.5, c.y - 4.0)], stroke);
    }

    resp
}

fn paint_checklist_button(
    ui: &mut egui::Ui,
    is_active: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text("Checklist interaktif");

    if is_active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), darken(header_color, 0.22));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let icon_color = if is_active {
        text_color
    } else {
        text_color.gamma_multiply(0.7)
    };
    let stroke = Stroke::new(1.4_f32, icon_color);

    ui.painter().line_segment(
        [Pos2::new(c.x - 6.0, c.y - 1.5), Pos2::new(c.x - 4.0, c.y + 0.8)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x - 4.0, c.y + 0.8), Pos2::new(c.x - 1.5, c.y - 4.0)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x + 0.5, c.y - 2.5), Pos2::new(c.x + 6.0, c.y - 2.5)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x - 5.5, c.y + 3.5), Pos2::new(c.x + 6.0, c.y + 3.5)],
        stroke,
    );

    resp
}

fn paint_checkbox(ui: &mut egui::Ui, checked: bool, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
    let box_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    let stroke_color = if checked {
        text_color.gamma_multiply(0.55)
    } else {
        text_color.gamma_multiply(0.8)
    };

    if checked {
        ui.painter().rect_filled(
            box_rect,
            CornerRadius::same(2),
            text_color.gamma_multiply(0.18),
        );
    }
    ui.painter().rect_stroke(
        box_rect,
        CornerRadius::same(2),
        Stroke::new(1.2_f32, stroke_color),
        egui::StrokeKind::Inside,
    );

    if checked {
        let c = box_rect.center();
        let check_stroke = Stroke::new(1.5_f32, text_color);
        ui.painter().line_segment(
            [Pos2::new(c.x - 3.2, c.y), Pos2::new(c.x - 0.8, c.y + 2.6)],
            check_stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - 0.8, c.y + 2.6), Pos2::new(c.x + 3.4, c.y - 2.6)],
            check_stroke,
        );
    }

    resp
}

fn paint_tiny_remove_button(ui: &mut egui::Ui, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let resp = resp.on_hover_text("Hapus item");
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(211, 47, 47, 40),
        );
    }
    let c = rect.center();
    let d = 3.0;
    let color = if resp.hovered() {
        Color32::from_rgb(183, 28, 28)
    } else {
        text_color.gamma_multiply(0.45)
    };
    let stroke = Stroke::new(1.3_f32, color);
    ui.painter()
        .line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], stroke);
    resp
}

fn paint_add_button(ui: &mut egui::Ui, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let resp = resp.on_hover_text("Tambah tugas");
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), text_color.gamma_multiply(0.12));
    }
    let c = rect.center();
    let stroke = Stroke::new(1.5_f32, text_color.gamma_multiply(0.75));
    ui.painter()
        .line_segment([Pos2::new(c.x - 4.0, c.y), Pos2::new(c.x + 4.0, c.y)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y - 4.0), Pos2::new(c.x, c.y + 4.0)], stroke);
    resp
}

fn paint_theme_button(
    ui: &mut egui::Ui,
    bg_color: Color32,
    header_color: Color32,
    text_color: Color32,
    is_open: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text("Ganti warna tema");

    if is_open {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), darken(header_color, 0.22));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    ui.painter().circle_filled(c, 5.2, bg_color);
    ui.painter().circle_stroke(
        c,
        5.5,
        Stroke::new(1.3_f32, text_color.gamma_multiply(0.75)),
    );

    resp
}

fn paint_collapse_button(
    ui: &mut egui::Ui,
    is_collapsed: bool,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text(if is_collapsed {
        "Buka catatan (double-click header)"
    } else {
        "Gulung catatan (double-click header)"
    });

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let stroke = Stroke::new(1.6_f32, text_color.gamma_multiply(0.75));
    if is_collapsed {
        ui.painter()
            .line_segment([Pos2::new(c.x - 2.0, c.y - 4.0), Pos2::new(c.x + 2.5, c.y)], stroke);
        ui.painter()
            .line_segment([Pos2::new(c.x - 2.0, c.y + 4.0), Pos2::new(c.x + 2.5, c.y)], stroke);
    } else {
        ui.painter()
            .line_segment([Pos2::new(c.x - 4.0, c.y - 2.0), Pos2::new(c.x, c.y + 2.5)], stroke);
        ui.painter()
            .line_segment([Pos2::new(c.x + 4.0, c.y - 2.0), Pos2::new(c.x, c.y + 2.5)], stroke);
    }

    resp
}

fn paint_pin_button(
    ui: &mut egui::Ui,
    is_pinned: bool,
    header_color: Color32,
    text_color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text(if is_pinned {
        "Unpin (Always on Top)"
    } else {
        "Pin (Always on Top)"
    });

    if is_pinned {
        let active_bg = darken(header_color, 0.22);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), active_bg);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let stroke_color = if is_pinned {
        text_color
    } else {
        text_color.gamma_multiply(0.65)
    };
    let stroke = Stroke::new(1.5_f32, stroke_color);

    let head_top = c.y - 5.0;
    let head_bottom = c.y + 1.0;
    if is_pinned {
        ui.painter().rect_filled(
            Rect::from_min_max(Pos2::new(c.x - 3.5, head_top), Pos2::new(c.x + 3.5, head_bottom)),
            CornerRadius::same(1),
            stroke_color,
        );
    } else {
        ui.painter().line_segment(
            [Pos2::new(c.x - 3.0, head_top), Pos2::new(c.x + 3.0, head_top)],
            stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x - 2.0, head_top), Pos2::new(c.x - 2.5, head_bottom)],
            stroke,
        );
        ui.painter().line_segment(
            [Pos2::new(c.x + 2.0, head_top), Pos2::new(c.x + 2.5, head_bottom)],
            stroke,
        );
    }
    ui.painter().line_segment(
        [
            Pos2::new(c.x - 4.5, head_bottom),
            Pos2::new(c.x + 4.5, head_bottom),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x, head_bottom), Pos2::new(c.x, c.y + 6.0)],
        stroke,
    );

    resp
}

pub(crate) fn paint_close_button_with_tooltip(
    ui: &mut egui::Ui,
    text_color: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(211, 47, 47, 48),
        );
    }

    let c = rect.center();
    let d = 4.2;
    let icon_color = if resp.hovered() {
        Color32::from_rgb(183, 28, 28)
    } else {
        text_color.gamma_multiply(0.75)
    };
    let stroke = Stroke::new(1.6_f32, icon_color);
    ui.painter()
        .line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], stroke);

    resp
}

/// Enables edge and corner resizing on our frameless (`decorations = false`) window.
pub(crate) fn handle_frameless_resize(
    ctx: &egui::Context,
    ui: &egui::Ui,
    rect: Rect,
    is_collapsed: bool,
) {
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };

    let left = pos.x - rect.left() <= RESIZE_MARGIN;
    let right = rect.right() - pos.x <= RESIZE_MARGIN;
    let top = !is_collapsed && pos.y - rect.top() <= RESIZE_MARGIN;
    let bottom = !is_collapsed && rect.bottom() - pos.y <= RESIZE_MARGIN;

    let direction = match (left, right, top, bottom) {
        (true, false, true, false) => Some((ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest)),
        (false, true, true, false) => Some((ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast)),
        (true, false, false, true) => Some((ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest)),
        (false, true, false, true) => Some((ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast)),
        (true, false, false, false) => Some((ResizeDirection::West, CursorIcon::ResizeWest)),
        (false, true, false, false) => Some((ResizeDirection::East, CursorIcon::ResizeEast)),
        (false, false, true, false) => Some((ResizeDirection::North, CursorIcon::ResizeNorth)),
        (false, false, false, true) => Some((ResizeDirection::South, CursorIcon::ResizeSouth)),
        _ => None,
    };

    if let Some((dir, cursor)) = direction {
        ui.ctx().set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_viewport_consumes_undo_and_both_redo_shortcuts() {
        let context = egui::Context::default();
        let mut note = Note::new("yellow", 0);
        let mut history = NoteHistory::default();
        let before = NoteSnapshot::capture(&note);
        note.content = "Baru".into();
        history.record(before, &note);

        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        for (key, modifiers, expected) in [
            (Key::Z, ctrl, ""),
            (Key::Y, ctrl, "Baru"),
            (Key::Z, ctrl, ""),
            (Key::Z, ctrl | Modifiers::SHIFT, "Baru"),
        ] {
            let _ = context.run(
                egui::RawInput {
                    focused: true,
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    assert!(apply_history_shortcuts(ctx, &mut note, &mut history));
                    assert_eq!(note.content, expected);
                    assert!(ctx.input(|input| input.events.is_empty()));
                },
            );
        }
    }

    #[test]
    fn build_rich_layout_job_maps_spans_and_plain_gaps() {
        let text = "Halo Dunia!";
        let runs = vec![
            TextStyleFlags {
                bold: true,
                underline: true,
                ..Default::default()
            }
            .to_run(0, 4),
            TextStyleFlags {
                italic: true,
                strikethrough: true,
                ..Default::default()
            }
            .to_run(5, 10),
        ];

        let job = build_rich_layout_job(
            text,
            &runs,
            240.0,
            Color32::BLACK,
            13.5,
            LoadedFontCaps {
                has_native_italic: true,
                has_native_bold_italic: true,
            },
        );

        assert_eq!(job.text, text);
        assert_eq!(job.sections.len(), 4);
        assert_eq!(
            job.sections[0].format.font_id.family,
            FontFamily::Name(FONT_FAMILY_BOLD.into())
        );
        assert_ne!(job.sections[0].format.underline, Stroke::NONE);
        assert_eq!(job.sections[1].format.font_id.family, FontFamily::Proportional);
        assert_eq!(
            job.sections[2].format.font_id.family,
            FontFamily::Name(FONT_FAMILY_ITALIC.into())
        );
        assert_ne!(job.sections[2].format.strikethrough, Stroke::NONE);
        assert_eq!(job.sections[3].format.font_id.family, FontFamily::Proportional);
    }
}
