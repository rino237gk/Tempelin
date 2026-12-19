use std::collections::BTreeSet;

use eframe::egui;
use eframe::egui::{
    Color32, CornerRadius, CursorIcon, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke,
    TextFormat, Vec2,
};
use uuid::Uuid;

use crate::clipboard::ClipboardHistory;
use crate::models::{Note, NoteTemplate, NoteTheme, format_reminder_local};
use crate::ui::note_window::{
    handle_frameless_resize, paint_close_button_with_tooltip, paint_drag_grip,
};
use crate::ui::theme::{
    color_to_hex, contrasting_text_hex, darken, is_builtin_theme_id, normalize_hex_color,
    parse_hex_color,
};

pub const MAIN_PANEL_DEFAULT_WIDTH: f32 = 340.0;
pub const MAIN_PANEL_DEFAULT_HEIGHT: f32 = 500.0;
pub const MAIN_PANEL_MIN_WIDTH: f32 = 270.0;
pub const MAIN_PANEL_MIN_HEIGHT: f32 = 340.0;

const HEADER_HEIGHT: f32 = 36.0;
const RESIZE_MARGIN: f32 = 6.0;

#[derive(Debug, Clone)]
pub struct CustomThemeDraft {
    pub open: bool,
    pub name: String,
    pub bg_hex: String,
    pub header_hex: String,
    pub text_hex: String,
    pub error: Option<String>,
}

impl Default for CustomThemeDraft {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            bg_hex: String::from("#E1BEE7"),
            header_hex: String::from("#BA68C8"),
            text_hex: String::from("#26182B"),
            error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainPanelTab {
    #[default]
    Notes,
    Archive,
    Trash,
    Clipboard,
}

#[derive(Debug, Default)]
pub struct MainPanelActions {
    pub close_panel: bool,
    pub new_note_template: Option<NoteTemplate>,
    pub open_and_focus_note: Option<String>,
    pub toggle_note_visibility: Option<String>,
    pub toggle_click_through: Option<String>,
    pub archive_note: Option<String>,
    pub unarchive_note: Option<String>,
    pub soft_delete_note: Option<String>,
    pub restore_note: Option<String>,
    pub delete_note_forever: Option<String>,
    pub empty_trash: bool,
    pub export_json: bool,
    pub export_markdown: bool,
    pub import_json: bool,
    pub add_custom_theme: Option<NoteTheme>,
    pub delete_custom_theme: Option<String>,
    pub choose_backup_dir: bool,
    pub clear_backup_dir: bool,
    pub clipboard_note: Option<String>,
    pub undo_trash: bool,
}

/// Returns `true` when `note` matches the search query across title, content, tags, or checklist labels.
pub fn note_matches_query(note: &Note, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }

    let needle = trimmed.to_lowercase();
    let tag_needle = needle.trim_start_matches('#');
    note.title.to_lowercase().contains(&needle)
        || note.content.to_lowercase().contains(&needle)
        || note
            .tags
            .iter()
            .any(|tag| !tag_needle.is_empty() && tag.to_lowercase().contains(tag_needle))
        || note
            .checklist
            .iter()
            .any(|item| item.label.to_lowercase().contains(&needle))
}

/// Builds a `LayoutJob` that highlights all case-insensitive occurrences of `query` in `text`.
pub fn build_highlighted_layout_job(
    text: &str,
    query: &str,
    font_size: f32,
    bold: bool,
    text_color: Color32,
    highlight_bg: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let base_family = if bold {
        egui::FontFamily::Name(crate::ui::theme::FONT_FAMILY_BOLD.into())
    } else {
        egui::FontFamily::Proportional
    };
    let normal_fmt = TextFormat {
        font_id: FontId::new(font_size, base_family.clone()),
        color: text_color,
        ..Default::default()
    };

    let trimmed = query.trim();
    if text.is_empty() || trimmed.is_empty() {
        job.append(text, 0.0, normal_fmt);
        return job;
    }

    let char_to_byte: Vec<usize> = text
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(text.len()))
        .collect();

    let mut lower_chars: Vec<char> = Vec::new();
    let mut lower_to_orig_char: Vec<usize> = Vec::new();
    for (orig_idx, ch) in text.chars().enumerate() {
        for lc in ch.to_lowercase() {
            lower_chars.push(lc);
            lower_to_orig_char.push(orig_idx);
        }
    }

    let needle_chars: Vec<char> = trimmed.to_lowercase().chars().collect();
    if needle_chars.is_empty() || needle_chars.len() > lower_chars.len() {
        job.append(text, 0.0, normal_fmt);
        return job;
    }

    let mut match_ranges_orig: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i + needle_chars.len() <= lower_chars.len() {
        if lower_chars[i..i + needle_chars.len()] == needle_chars[..] {
            let orig_start = lower_to_orig_char[i];
            let orig_end = lower_to_orig_char[i + needle_chars.len() - 1] + 1;
            if match_ranges_orig
                .last()
                .is_none_or(|&(_, prev_end)| orig_start >= prev_end)
            {
                match_ranges_orig.push((orig_start, orig_end));
            }
            i += needle_chars.len();
        } else {
            i += 1;
        }
    }

    if match_ranges_orig.is_empty() {
        job.append(text, 0.0, normal_fmt);
        return job;
    }

    let highlight_fmt = TextFormat {
        font_id: FontId::new(font_size, base_family),
        color: Color32::from_rgb(0x11, 0x11, 0x11),
        background: highlight_bg,
        ..Default::default()
    };

    let mut cursor_orig = 0;
    for (start_orig, end_orig) in match_ranges_orig {
        if cursor_orig < start_orig {
            job.append(
                &text[char_to_byte[cursor_orig]..char_to_byte[start_orig]],
                0.0,
                normal_fmt.clone(),
            );
        }
        job.append(
            &text[char_to_byte[start_orig]..char_to_byte[end_orig]],
            0.0,
            highlight_fmt.clone(),
        );
        cursor_orig = end_orig;
    }

    let orig_len = char_to_byte.len() - 1;
    if cursor_orig < orig_len {
        job.append(
            &text[char_to_byte[cursor_orig]..char_to_byte[orig_len]],
            0.0,
            normal_fmt,
        );
    }

    job
}

/// Builds a compact 2-line preview from `note.content` (or checklist items when content is empty).
pub fn note_preview_text(note: &Note) -> String {
    let mut lines: Vec<String> = note
        .content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(2)
        .map(|line| truncate_chars(line, 56))
        .collect();

    if lines.is_empty() && !note.checklist.is_empty() {
        let mut sorted: Vec<_> = note.checklist.iter().collect();
        sorted.sort_by_key(|item| item.sort_order);
        lines = sorted
            .into_iter()
            .take(2)
            .map(|item| {
                let mark = if item.is_checked { "[x]" } else { "[ ]" };
                truncate_chars(&format!("{mark} {}", item.label.trim()), 56)
            })
            .collect();
    }

    if lines.is_empty() {
        String::from("Catatan kosong")
    } else {
        lines.join("\n")
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

/// Renders the frameless Notes Manager panel (tabs, tag chips, custom themes, keyboard navigation).
#[allow(clippy::too_many_arguments)]
pub fn render_main_panel(
    ctx: &egui::Context,
    notes: &[Note],
    themes: &[NoteTheme],
    search_query: &mut String,
    selected_tag: &mut Option<String>,
    active_tab: &mut MainPanelTab,
    selected_idx: &mut usize,
    just_opened: &mut bool,
    custom_theme_draft: &mut CustomThemeDraft,
    confirm_delete_id: &mut Option<String>,
    confirm_empty_trash: &mut bool,
    status_message: Option<&str>,
    backup_dir: Option<&str>,
    backup_error: Option<&str>,
    clipboard: &ClipboardHistory,
    can_undo_trash: bool,
) -> MainPanelActions {
    let mut actions = MainPanelActions::default();

    let bg_color = Color32::from_rgb(0xF5, 0xF5, 0xF5);
    let header_color = Color32::from_rgb(0xEC, 0xEC, 0xEC);
    let border_color = Color32::from_rgb(0xD5, 0xD5, 0xD5);
    let text_color = Color32::from_rgb(0x22, 0x22, 0x22);

    let active_count = notes.iter().filter(|n| n.is_active()).count();
    let archive_count = notes
        .iter()
        .filter(|n| !n.is_trashed() && n.is_archived)
        .count();
    let trash_count = notes.iter().filter(|n| n.is_trashed()).count();

    let panel_frame = egui::Frame::new()
        .fill(bg_color)
        .inner_margin(0.0)
        .stroke(Stroke::new(1.0_f32, border_color));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ctx, |ui| {
            let full_rect = ui.max_rect();
            handle_frameless_resize(ctx, ui, full_rect, false);

            // 1. Custom Draggable Header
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

            let drag_resp = ui.interact(
                header_rect.shrink2(Vec2::new(RESIZE_MARGIN, 0.0)),
                ui.id().with("main_panel_drag"),
                Sense::drag(),
            );
            if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }

            ui.scope_builder(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(10.0);
                    paint_drag_grip(ui, text_color);
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Tempelin")
                            .size(14.0)
                            .strong()
                            .color(text_color),
                    );
                    ui.add_space(4.0);
                    paint_count_pill(ui, active_count);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(8.0);
                        if paint_close_button_with_tooltip(
                            ui,
                            text_color,
                            "Tutup Notes Manager",
                        )
                        .clicked()
                        {
                            actions.close_panel = true;
                        }

                        ui.menu_button(
                            egui::RichText::new("▾").size(12.0).color(text_color),
                            |ui| {
                                ui.label(
                                    egui::RichText::new("Buat dari template:")
                                        .size(11.0)
                                        .strong()
                                        .color(Color32::from_rgb(0x66, 0x66, 0x66)),
                                );
                                ui.separator();
                                for &template in NoteTemplate::all() {
                                    if ui.button(template.label()).clicked() {
                                        actions.new_note_template = Some(template);
                                        ui.close_menu();
                                    }
                                }
                            },
                        )
                        .response
                        .on_hover_text("Buat catatan dari template");

                        if paint_new_note_button(ui, text_color).clicked() {
                            actions.new_note_template = Some(NoteTemplate::Blank);
                        }
                        ui.menu_button("Pengaturan", |ui| {
                            if let Some(path) = backup_dir {
                                ui.label("Folder backup");
                                ui.label(egui::RichText::new(path).small()).on_hover_text(path);
                                if let Some(error) = backup_error {
                                    ui.label(format!("Backup gagal. {error}"));
                                }
                            }
                            if ui.button("Pilih Folder Backup…").clicked() {
                                actions.choose_backup_dir = true;
                                ui.close_menu();
                            }
                            if backup_dir.is_some() && ui.button("Nonaktifkan Backup").clicked() {
                                actions.clear_backup_dir = true;
                                ui.close_menu();
                            }
                        });
                    });
                });
            });

            // 2. Body: Tabs + Search Bar + Tag Chips + Scrollable List + Footer
            let body_rect = Rect::from_min_max(
                Pos2::new(full_rect.left(), header_rect.bottom()),
                full_rect.max,
            )
            .shrink(10.0);

            ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                render_tab_bar(
                    ui,
                    active_tab,
                    active_count,
                    archive_count,
                    trash_count,
                    selected_idx,
                    confirm_delete_id,
                    confirm_empty_trash,
                );
                ui.add_space(6.0);

                let tab = *active_tab;
                let viewing_clipboard = tab == MainPanelTab::Clipboard;
                let available_tags: Vec<String> = notes
                    .iter()
                    .filter(|note| match tab {
                        MainPanelTab::Notes => note.is_active(),
                        MainPanelTab::Archive => !note.is_trashed() && note.is_archived,
                        MainPanelTab::Trash | MainPanelTab::Clipboard => false,
                    })
                    .flat_map(|note| &note.tags)
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if !viewing_clipboard
                    && let Some(tag) = selected_tag.as_deref()
                    && !available_tags.iter().any(|t| t == tag)
                {
                    *selected_tag = None;
                }

                let mut filtered_indices: Vec<usize> = notes
                    .iter()
                    .enumerate()
                    .filter(|(_, note)| {
                        let tab_match = match tab {
                            MainPanelTab::Notes => note.is_active(),
                            MainPanelTab::Archive => !note.is_trashed() && note.is_archived,
                            MainPanelTab::Trash => note.is_trashed(),
                            MainPanelTab::Clipboard => false,
                        };
                        let tag_match = selected_tag
                            .as_deref()
                            .is_none_or(|sel| note.tags.iter().any(|t| t == sel));
                        tab_match && tag_match && note_matches_query(note, search_query)
                    })
                    .map(|(idx, _)| idx)
                    .collect();

                if tab == MainPanelTab::Trash {
                    filtered_indices.sort_by(|&a, &b| notes[b].deleted_at.cmp(&notes[a].deleted_at));
                } else {
                    filtered_indices.sort_by(|&a, &b| notes[b].updated_at.cmp(&notes[a].updated_at));
                }

                if filtered_indices.is_empty() {
                    *selected_idx = 0;
                } else if *selected_idx >= filtered_indices.len() {
                    *selected_idx = filtered_indices.len() - 1;
                }

                // Keyboard-first navigation (Up/Down/Enter/Esc) when custom theme editor is closed.
                let mut nav_moved = false;
                if !custom_theme_draft.open && !viewing_clipboard {
                    let (down, up, enter, esc) = ctx.input_mut(|i| {
                        (
                            i.consume_key(Modifiers::NONE, Key::ArrowDown),
                            i.consume_key(Modifiers::NONE, Key::ArrowUp),
                            i.consume_key(Modifiers::NONE, Key::Enter),
                            i.consume_key(Modifiers::NONE, Key::Escape),
                        )
                    });
                    if down && !filtered_indices.is_empty() {
                        *selected_idx = (*selected_idx + 1) % filtered_indices.len();
                        nav_moved = true;
                    } else if up && !filtered_indices.is_empty() {
                        *selected_idx = if *selected_idx == 0 {
                            filtered_indices.len() - 1
                        } else {
                            *selected_idx - 1
                        };
                        nav_moved = true;
                    }

                    if enter
                        && !filtered_indices.is_empty()
                        && confirm_delete_id.is_none()
                        && !*confirm_empty_trash
                    {
                        let note_id = notes[filtered_indices[*selected_idx]].id.clone();
                        match tab {
                            MainPanelTab::Notes | MainPanelTab::Archive => {
                                actions.open_and_focus_note = Some(note_id);
                            }
                            MainPanelTab::Trash => {
                                actions.restore_note = Some(note_id);
                            }
                            MainPanelTab::Clipboard => {}
                        }
                    }

                    if esc {
                        if !search_query.is_empty() {
                            search_query.clear();
                            *selected_idx = 0;
                        } else {
                            actions.close_panel = true;
                        }
                    }
                }

                if !viewing_clipboard
                    && render_search_bar(ctx, ui, search_query, just_opened, text_color)
                {
                    *selected_idx = 0;
                }

                if !available_tags.is_empty() && !custom_theme_draft.open {
                    ui.add_space(6.0);
                    if render_tag_filter_bar(ui, &available_tags, selected_tag, text_color) {
                        *selected_idx = 0;
                    }
                }

                ui.add_space(8.0);

                if can_undo_trash {
                    ui.horizontal(|ui| {
                        ui.label("Catatan dipindahkan ke Trash.");
                        actions.undo_trash = ui.button("Undo").clicked();
                    });
                    ui.add_space(6.0);
                }

                if *active_tab == MainPanelTab::Trash && trash_count > 0 && !custom_theme_draft.open
                {
                    render_trash_toolbar(ui, confirm_empty_trash, &mut actions, text_color);
                    ui.add_space(6.0);
                }

                let footer_reserve = if status_message.is_some() { 54.0 } else { 34.0 };
                let list_height = (ui.available_height() - footer_reserve).max(80.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), list_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        if viewing_clipboard {
                            render_clipboard(ui, clipboard, &mut actions);
                            return;
                        }
                        if custom_theme_draft.open {
                            egui::ScrollArea::vertical()
                                .id_salt("custom_theme_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    render_custom_theme_editor(
                                        ui,
                                        themes,
                                        custom_theme_draft,
                                        &mut actions,
                                        text_color,
                                    );
                                });
                            return;
                        }

                        if filtered_indices.is_empty() {
                            ui.add_space(28.0);
                            ui.vertical_centered(|ui| {
                                let msg = if !search_query.trim().is_empty()
                                    || selected_tag.is_some()
                                {
                                    "Tidak ada catatan yang cocok dengan filter."
                                } else if tab == MainPanelTab::Trash {
                                    "Trash kosong."
                                } else if tab == MainPanelTab::Archive {
                                    "Archive kosong."
                                } else {
                                    "Belum ada catatan aktif.\nKlik tombol + di kanan atas untuk membuat."
                                };
                                ui.label(
                                    egui::RichText::new(msg)
                                        .size(12.5)
                                        .color(Color32::from_rgb(0x75, 0x75, 0x75)),
                                );
                            });
                            return;
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("notes_list_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (list_pos, idx) in filtered_indices.into_iter().enumerate() {
                                    let note = &notes[idx];
                                    let theme =
                                        crate::ui::theme::resolve_theme(themes, &note.theme_id);
                                    let is_selected = list_pos == *selected_idx;
                                    let card_resp = match tab {
                                        MainPanelTab::Notes => render_note_card(
                                            ui,
                                            note,
                                            &theme,
                                            search_query,
                                            selected_tag,
                                            is_selected,
                                            &mut actions,
                                        ),
                                        MainPanelTab::Clipboard => unreachable!(),
                                        MainPanelTab::Archive => render_archive_card(
                                            ui,
                                            note,
                                            &theme,
                                            search_query,
                                            selected_tag,
                                            is_selected,
                                            &mut actions,
                                        ),
                                        MainPanelTab::Trash => render_trash_card(
                                            ui,
                                            note,
                                            &theme,
                                            search_query,
                                            is_selected,
                                            confirm_delete_id,
                                            &mut actions,
                                        ),
                                    };
                                    if card_resp.clicked() {
                                        *selected_idx = list_pos;
                                    }
                                    if is_selected && nav_moved {
                                        card_resp.scroll_to_me(Some(egui::Align::Center));
                                    }
                                    ui.add_space(8.0);
                                }
                            });
                    },
                );

                // 3. Status Banner + Export/Import/Theme Footer
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Export JSON").size(10.8))
                                    .min_size(Vec2::new(72.0, 22.0)),
                            )
                            .on_hover_text("Backup seluruh catatan ke file .json")
                            .clicked()
                        {
                            actions.export_json = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Export MD").size(10.8))
                                    .min_size(Vec2::new(66.0, 22.0)),
                            )
                            .on_hover_text("Ekspor catatan aktif ke file Markdown (.md)")
                            .clicked()
                        {
                            actions.export_markdown = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Import").size(10.8))
                                    .min_size(Vec2::new(50.0, 22.0)),
                            )
                            .on_hover_text("Impor & gabungkan catatan dari backup .json")
                            .clicked()
                        {
                            actions.import_json = true;
                        }
                        let theme_btn = egui::Button::new(
                            egui::RichText::new("Tema")
                                .size(10.8)
                                .color(if custom_theme_draft.open {
                                    Color32::WHITE
                                } else {
                                    text_color
                                }),
                        )
                        .fill(if custom_theme_draft.open {
                            Color32::from_rgb(0x37, 0x47, 0x4F)
                        } else {
                            Color32::from_rgb(0xE8, 0xE8, 0xE8)
                        })
                        .min_size(Vec2::new(46.0, 22.0));
                        if ui
                            .add(theme_btn)
                            .on_hover_text("Buat & kelola warna tema kustom")
                            .clicked()
                        {
                            custom_theme_draft.open = !custom_theme_draft.open;
                            custom_theme_draft.error = None;
                            if custom_theme_draft.open && viewing_clipboard {
                                *active_tab = MainPanelTab::Notes;
                            }
                        }
                    });

                    if let Some(msg) = status_message {
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(msg)
                                .size(11.0)
                                .color(Color32::from_rgb(0x2E, 0x7D, 0x32)),
                        );
                    }
                });
            });
        });

    actions
}

fn render_clipboard(ui: &mut egui::Ui, history: &ClipboardHistory, actions: &mut MainPanelActions) {
    history.set_visible(true);
    let items = history.items();
    if items.is_empty() {
        ui.label("Riwayat clipboard kosong.");
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("clipboard_history")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for text in items.iter() {
                ui.label(truncate_chars(text, 180));
                ui.horizontal(|ui| {
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    if ui.button("Save as Note").clicked() {
                        actions.clipboard_note = Some(text.clone());
                    }
                });
                ui.separator();
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_tab_bar(
    ui: &mut egui::Ui,
    active_tab: &mut MainPanelTab,
    active_count: usize,
    archive_count: usize,
    trash_count: usize,
    selected_idx: &mut usize,
    confirm_delete_id: &mut Option<String>,
    confirm_empty_trash: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        let tabs = [
            (MainPanelTab::Notes, format!("Notes ({active_count})")),
            (
                MainPanelTab::Archive,
                format!("Archive ({archive_count})"),
            ),
            (MainPanelTab::Trash, format!("Trash ({trash_count})")),
            (MainPanelTab::Clipboard, "Clipboard".to_owned()),
        ];

        for (tab, label) in tabs {
            let selected = *active_tab == tab;
            let btn = egui::Button::new(egui::RichText::new(label).size(11.5).strong())
                .fill(if selected {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(0xE8, 0xE8, 0xE8)
                })
                .min_size(Vec2::new(0.0, 24.0));

            if ui.add(btn).clicked() && !selected {
                *active_tab = tab;
                *selected_idx = 0;
                *confirm_delete_id = None;
                *confirm_empty_trash = false;
            }
        }
    });
}

fn render_tag_filter_bar(
    ui: &mut egui::Ui,
    tags: &[String],
    selected_tag: &mut Option<String>,
    text_color: Color32,
) -> bool {
    let mut changed = false;
    egui::ScrollArea::horizontal()
        .id_salt("main_panel_tag_chips")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let all_selected = selected_tag.is_none();
                let all_btn = egui::Button::new(
                    egui::RichText::new("Semua")
                        .size(10.5)
                        .color(if all_selected {
                            Color32::WHITE
                        } else {
                            text_color
                        }),
                )
                .fill(if all_selected {
                    Color32::from_rgb(0x37, 0x47, 0x4F)
                } else {
                    Color32::from_rgb(0xE6, 0xE6, 0xE6)
                })
                .min_size(Vec2::new(48.0, 20.0));
                if ui.add(all_btn).clicked() {
                    *selected_tag = None;
                    changed = true;
                }

                for tag in tags {
                    let is_sel = selected_tag.as_deref() == Some(tag.as_str());
                    let btn = egui::Button::new(
                        egui::RichText::new(format!("#{tag}"))
                            .size(10.5)
                            .color(if is_sel {
                                Color32::WHITE
                            } else {
                                text_color
                            }),
                    )
                    .fill(if is_sel {
                        Color32::from_rgb(0x37, 0x47, 0x4F)
                    } else {
                        Color32::from_rgb(0xE6, 0xE6, 0xE6)
                    })
                    .min_size(Vec2::new(36.0, 20.0));

                    if ui.add(btn).clicked() {
                        *selected_tag = if is_sel { None } else { Some(tag.clone()) };
                        changed = true;
                    }
                }
            });
        });
    changed
}

fn render_custom_theme_editor(
    ui: &mut egui::Ui,
    themes: &[NoteTheme],
    draft: &mut CustomThemeDraft,
    actions: &mut MainPanelActions,
    text_color: Color32,
) {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD5, 0xD5, 0xD5)))
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Tema Kustom Baru")
                        .size(12.5)
                        .strong()
                        .color(text_color),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Tutup").clicked() {
                        draft.open = false;
                        draft.error = None;
                    }
                });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Nama:").size(11.5).color(text_color));
                ui.add(
                    egui::TextEdit::singleline(&mut draft.name)
                        .hint_text("Mis. Lavender Pastel"),
                );
            });
            ui.add_space(6.0);

            render_hex_color_row(ui, "Background", &mut draft.bg_hex, text_color);
            ui.add_space(4.0);
            render_hex_color_row(ui, "Header", &mut draft.header_hex, text_color);
            ui.add_space(4.0);
            render_hex_color_row(ui, "Teks", &mut draft.text_hex, text_color);

            ui.add_space(6.0);
            if ui.button("Auto Kontras Teks").clicked()
                && let Some(bg_norm) = normalize_hex_color(&draft.bg_hex)
            {
                let bg = parse_hex_color(&bg_norm);
                draft.text_hex = contrasting_text_hex(bg);
            }

            // Live swatch preview
            let prev_bg = parse_hex_color(&draft.bg_hex);
            let prev_hdr = parse_hex_color(&draft.header_hex);
            let prev_txt = parse_hex_color(&draft.text_hex);
            ui.add_space(6.0);
            egui::Frame::new()
                .fill(prev_bg)
                .corner_radius(CornerRadius::same(4))
                .stroke(Stroke::new(1.0_f32, darken(prev_hdr, 0.22)))
                .inner_margin(0.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Frame::new()
                        .fill(prev_hdr)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let preview_title = if draft.name.trim().is_empty() {
                                "Preview Tema"
                            } else {
                                draft.name.trim()
                            };
                            ui.label(
                                egui::RichText::new(preview_title)
                                    .size(11.0)
                                    .strong()
                                    .color(prev_txt),
                            );
                        });
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Contoh teks catatan sticky note.")
                                    .size(11.0)
                                    .color(prev_txt),
                            );
                        });
                });

            if let Some(err) = &draft.error {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(err.as_str())
                        .size(11.0)
                        .color(Color32::from_rgb(0xC6, 0x28, 0x28)),
                );
            }

            ui.add_space(6.0);
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Simpan Tema")
                            .size(11.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(0x2E, 0x7D, 0x32)),
                )
                .clicked()
            {
                let bg_norm = normalize_hex_color(&draft.bg_hex);
                let hdr_norm = normalize_hex_color(&draft.header_hex);
                let txt_norm = normalize_hex_color(&draft.text_hex);
                match (bg_norm, hdr_norm, txt_norm) {
                    (Some(bg_hex), Some(header_hex), Some(text_hex)) => {
                        let name = if draft.name.trim().is_empty() {
                            String::from("Tema Kustom")
                        } else {
                            draft.name.trim().to_owned()
                        };
                        let id = format!("custom-{}", &Uuid::new_v4().to_string()[..8]);
                        actions.add_custom_theme = Some(NoteTheme {
                            id,
                            name,
                            bg_hex,
                            header_hex,
                            text_hex,
                        });
                        *draft = CustomThemeDraft::default();
                    }
                    _ => {
                        draft.error = Some("Masukkan warna hex 6 digit yang valid (mis. #FFF59D).".to_owned());
                    }
                }
            }

            let custom_list: Vec<&NoteTheme> = themes
                .iter()
                .filter(|t| !is_builtin_theme_id(&t.id))
                .collect();
            if !custom_list.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Tema Kustom Tersimpan:")
                        .size(11.0)
                        .strong()
                        .color(text_color),
                );
                ui.add_space(4.0);
                for theme in custom_list {
                    ui.horizontal(|ui| {
                        let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        ui.painter().circle_filled(
                            dot_rect.center(),
                            6.5,
                            parse_hex_color(&theme.header_hex),
                        );
                        ui.label(egui::RichText::new(&theme.name).size(11.0).color(text_color));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if paint_close_button_with_tooltip(ui, text_color, "Hapus tema kustom")
                                .clicked()
                            {
                                actions.delete_custom_theme = Some(theme.id.clone());
                            }
                        });
                    });
                }
            }
        });
}

fn render_hex_color_row(
    ui: &mut egui::Ui,
    label: &str,
    hex: &mut String,
    text_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(78.0, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(egui::RichText::new(label).size(11.5).color(text_color));
            },
        );
        let mut color = normalize_hex_color(hex)
            .map(|h| parse_hex_color(&h))
            .unwrap_or_else(|| parse_hex_color(hex));
        if ui.color_edit_button_srgba(&mut color).changed() {
            *hex = color_to_hex(color);
        }
        ui.add_sized(
            [90.0, 20.0],
            egui::TextEdit::singleline(hex).hint_text("#RRGGBB"),
        );
    });
}

fn render_trash_toolbar(
    ui: &mut egui::Ui,
    confirm_empty_trash: &mut bool,
    actions: &mut MainPanelActions,
    text_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Otomatis terhapus setelah 30 hari")
                .size(10.5)
                .color(Color32::from_rgb(0x75, 0x75, 0x75)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if *confirm_empty_trash {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Batal").size(10.8).color(text_color),
                        )
                        .min_size(Vec2::new(42.0, 20.0)),
                    )
                    .clicked()
                {
                    *confirm_empty_trash = false;
                }
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Kosongkan?")
                                .size(10.8)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(0xC6, 0x28, 0x28))
                        .min_size(Vec2::new(72.0, 20.0)),
                    )
                    .clicked()
                {
                    actions.empty_trash = true;
                    *confirm_empty_trash = false;
                }
            } else if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new("Empty Trash")
                            .size(10.8)
                            .color(Color32::from_rgb(0xC6, 0x28, 0x28)),
                    )
                    .min_size(Vec2::new(76.0, 20.0)),
                )
                .clicked()
            {
                *confirm_empty_trash = true;
            }
        });
    });
}

fn render_search_bar(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    search_query: &mut String,
    just_opened: &mut bool,
    text_color: Color32,
) -> bool {
    let mut query_changed = false;
    let frame = egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD8, 0xD8, 0xD8)))
        .inner_margin(egui::Margin::symmetric(8, 6));

    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            paint_search_icon(ui, Color32::from_rgb(0x7A, 0x7A, 0x7A));
            ui.add_space(4.0);

            let clear_reserve = if search_query.is_empty() { 0.0 } else { 20.0 };
            let input_width = (ui.available_width() - clear_reserve).max(60.0);
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = Color32::TRANSPARENT;
            visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            visuals.widgets.hovered.bg_fill = Color32::TRANSPARENT;
            visuals.widgets.active.bg_fill = Color32::TRANSPARENT;

            let search_id = ui.id().with("main_panel_search_input");
            let resp = ui.add_sized(
                [input_width, 18.0],
                egui::TextEdit::singleline(search_query)
                    .id(search_id)
                    .frame(false)
                    .text_color(text_color)
                    .hint_text(
                        egui::RichText::new("Cari catatan, tag, atau checklist...")
                            .color(Color32::from_rgb(0x9A, 0x9A, 0x9A)),
                    ),
            );
            if *just_opened {
                ctx.memory_mut(|m| m.request_focus(search_id));
                *just_opened = false;
            }
            if resp.changed() {
                query_changed = true;
            }

            if !search_query.is_empty()
                && paint_close_button_with_tooltip(ui, text_color, "Bersihkan pencarian")
                    .clicked()
            {
                search_query.clear();
                query_changed = true;
            }
        });
    });
    query_changed
}

fn render_note_card(
    ui: &mut egui::Ui,
    note: &Note,
    theme: &NoteTheme,
    search_query: &str,
    selected_tag: &mut Option<String>,
    is_selected: bool,
    actions: &mut MainPanelActions,
) -> egui::Response {
    let accent = parse_hex_color(&theme.header_hex);
    let card_border = if is_selected {
        Color32::from_rgb(0x19, 0x76, 0xD2)
    } else {
        Color32::from_rgb(0xE0, 0xE0, 0xE0)
    };
    let border_width = if is_selected { 1.8_f32 } else { 1.0_f32 };
    let title_color = Color32::from_rgb(0x22, 0x22, 0x22);
    let preview_color = Color32::from_rgb(0x55, 0x55, 0x55);
    let highlight_bg = Color32::from_rgb(0xFF, 0xEC, 0x8B);

    let card_resp = egui::Frame::new()
        .fill(Color32::WHITE)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(border_width, card_border))
        .inner_margin(egui::Margin {
            left: 10,
            right: 10,
            top: 10,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let content_resp = ui
                .vertical(|ui| {
                    ui.horizontal(|ui| {
                        let title_text = if note.title.trim().is_empty() {
                            "Tanpa Judul"
                        } else {
                            note.title.trim()
                        };
                        let badge_reserve = 58.0
                            + if note.is_pinned { 46.0 } else { 0.0 }
                            + if note.is_click_through { 44.0 } else { 0.0 }
                            + if note.is_locked { 46.0 } else { 0.0 }
                            + if note.is_privacy_blur { 36.0 } else { 0.0 };
                        let title_max_w = (ui.available_width() - badge_reserve).max(40.0);
                        let title_truncated = truncate_chars(title_text, 24);
                        let title_job = build_highlighted_layout_job(
                            &title_truncated,
                            search_query,
                            13.0,
                            true,
                            title_color,
                            highlight_bg,
                        );
                        ui.add_sized(
                            [title_max_w, 18.0],
                            egui::Label::new(title_job).truncate(),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (vis_label, vis_bg, vis_fg) = if note.is_visible {
                                (
                                    "Visible",
                                    Color32::from_rgb(0xE8, 0xF5, 0xE9),
                                    Color32::from_rgb(0x2E, 0x7D, 0x32),
                                )
                            } else {
                                (
                                    "Hidden",
                                    Color32::from_rgb(0xEE, 0xEE, 0xEE),
                                    Color32::from_rgb(0x66, 0x66, 0x66),
                                )
                            };
                            paint_status_badge(ui, vis_label, vis_bg, vis_fg);

                            if note.is_pinned {
                                paint_status_badge(
                                    ui,
                                    "Pinned",
                                    Color32::from_rgb(0xFF, 0xF3, 0xCD),
                                    Color32::from_rgb(0x9A, 0x67, 0x00),
                                );
                            }

                            if note.is_click_through {
                                paint_status_badge(
                                    ui,
                                    "Ghost",
                                    Color32::from_rgb(0xF3, 0xE5, 0xF5),
                                    Color32::from_rgb(0x6A, 0x1B, 0x9A),
                                );
                            }

                            if note.is_locked {
                                paint_status_badge(
                                    ui,
                                    "Locked",
                                    Color32::from_rgb(0xE3, 0xF2, 0xFD),
                                    Color32::from_rgb(0x15, 0x65, 0xC0),
                                );
                            }

                            if note.is_privacy_blur {
                                paint_status_badge(
                                    ui,
                                    "Blur",
                                    Color32::from_rgb(0xED, 0xE7, 0xF6),
                                    Color32::from_rgb(0x45, 0x27, 0xA0),
                                );
                            }
                        });
                    });

                    ui.add_space(4.0);
                    if note.is_privacy_blur {
                        ui.label(
                            egui::RichText::new("••••• (Mode Privasi)")
                                .size(11.8)
                                .color(Color32::from_rgb(0x88, 0x88, 0x88)),
                        );
                    } else {
                        let preview = note_preview_text(note);
                        let is_empty_note =
                            note.content.trim().is_empty() && note.checklist.is_empty();
                        let preview_fg = if is_empty_note {
                            Color32::from_rgb(0x99, 0x99, 0x99)
                        } else {
                            preview_color
                        };
                        let preview_job = build_highlighted_layout_job(
                            &preview,
                            search_query,
                            11.8,
                            false,
                            preview_fg,
                            highlight_bg,
                        );
                        ui.label(preview_job);
                    }

                    if !note.checklist.is_empty() && !note.is_privacy_blur {
                        let done = note.checklist.iter().filter(|c| c.is_checked).count();
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Checklist: {done}/{}",
                                note.checklist.len()
                            ))
                            .size(10.8)
                            .color(darken(accent, 0.35)),
                        );
                    }

                    if !note.images.is_empty() {
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(format!("Gambar: {}", note.images.len()))
                                .size(10.5)
                                .color(Color32::from_rgb(0x54, 0x6E, 0x7A)),
                        );
                    }

                    if let Some(proc_name) = &note.pinned_process {
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(format!("App: {proc_name}"))
                                .size(10.5)
                                .color(Color32::from_rgb(0x6A, 0x1B, 0x9A)),
                        );
                    }

                    if let Some(rem) = note.reminder_at.as_deref().and_then(format_reminder_local)
                    {
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(format!("Pengingat: {rem}"))
                                .size(10.5)
                                .color(Color32::from_rgb(0x15, 0x65, 0xC0)),
                        );
                    }
                })
                .response;

            let click_resp = ui
                .interact(
                    content_resp.rect,
                    ui.id().with(("card_open", &note.id)),
                    Sense::click(),
                )
                .on_hover_text("Double-click / Enter untuk membuka & fokus catatan");
            if click_resp.double_clicked() {
                actions.open_and_focus_note = Some(note.id.clone());
            }

            if !note.tags.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &note.tags {
                        let is_sel = selected_tag.as_deref() == Some(tag.as_str());
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!("#{tag}"))
                                        .size(10.0)
                                        .color(if is_sel {
                                            Color32::WHITE
                                        } else {
                                            Color32::from_rgb(0x45, 0x5A, 0x64)
                                        }),
                                )
                                .fill(if is_sel {
                                    Color32::from_rgb(0x37, 0x47, 0x4F)
                                } else {
                                    Color32::from_rgb(0xEC, 0xEF, 0xF1)
                                })
                                .min_size(Vec2::new(24.0, 17.0)),
                            )
                            .clicked()
                        {
                            *selected_tag = if is_sel { None } else { Some(tag.clone()) };
                        }
                    }
                });
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let toggle_label = if note.is_visible { "Hide" } else { "Show" };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(toggle_label).size(11.0))
                            .min_size(Vec2::new(46.0, 22.0)),
                    )
                    .clicked()
                {
                    actions.toggle_note_visibility = Some(note.id.clone());
                }

                let ghost_btn = if note.is_click_through {
                    egui::Button::new(
                        egui::RichText::new("Ghost ON")
                            .size(11.0)
                            .color(Color32::from_rgb(0x6A, 0x1B, 0x9A)),
                    )
                    .fill(Color32::from_rgb(0xF3, 0xE5, 0xF5))
                    .min_size(Vec2::new(64.0, 22.0))
                } else {
                    egui::Button::new(egui::RichText::new("Ghost").size(11.0))
                        .min_size(Vec2::new(46.0, 22.0))
                };
                if ui
                    .add(ghost_btn)
                    .on_hover_text("Toggle Click-Through (Ghost Mode)")
                    .clicked()
                {
                    actions.toggle_click_through = Some(note.id.clone());
                }

                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("Archive").size(11.0))
                            .min_size(Vec2::new(54.0, 22.0)),
                    )
                    .on_hover_text("Pindahkan ke Archive (tersimpan tanpa dihapus)")
                    .clicked()
                {
                    actions.archive_note = Some(note.id.clone());
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if paint_trash_button(ui, "Pindahkan ke Trash").clicked() {
                        actions.soft_delete_note = Some(note.id.clone());
                    }
                });
            });

            click_resp
        });

    paint_card_accent(ui, card_resp.response.rect, accent);
    card_resp.inner
}

fn render_archive_card(
    ui: &mut egui::Ui,
    note: &Note,
    theme: &NoteTheme,
    search_query: &str,
    selected_tag: &mut Option<String>,
    is_selected: bool,
    actions: &mut MainPanelActions,
) -> egui::Response {
    let accent = parse_hex_color(&theme.header_hex);
    let card_border = if is_selected {
        Color32::from_rgb(0x19, 0x76, 0xD2)
    } else {
        Color32::from_rgb(0xE0, 0xE0, 0xE0)
    };
    let border_width = if is_selected { 1.8_f32 } else { 1.0_f32 };
    let title_color = Color32::from_rgb(0x37, 0x37, 0x37);
    let preview_color = Color32::from_rgb(0x66, 0x66, 0x66);
    let highlight_bg = Color32::from_rgb(0xFF, 0xEC, 0x8B);

    let card_resp = egui::Frame::new()
        .fill(Color32::from_rgb(0xFB, 0xFB, 0xFB))
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(border_width, card_border))
        .inner_margin(egui::Margin {
            left: 10,
            right: 10,
            top: 10,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let content_resp = ui
                .vertical(|ui| {
                    let title_text = if note.title.trim().is_empty() {
                        "Tanpa Judul"
                    } else {
                        note.title.trim()
                    };
                    let title_job = build_highlighted_layout_job(
                        &truncate_chars(title_text, 28),
                        search_query,
                        13.0,
                        true,
                        title_color,
                        highlight_bg,
                    );
                    ui.label(title_job);

                    ui.add_space(4.0);
                    let preview = note_preview_text(note);
                    let preview_job = build_highlighted_layout_job(
                        &preview,
                        search_query,
                        11.5,
                        false,
                        preview_color,
                        highlight_bg,
                    );
                    ui.label(preview_job);
                })
                .response;

            let click_resp = ui
                .interact(
                    content_resp.rect,
                    ui.id().with(("archive_card_open", &note.id)),
                    Sense::click(),
                )
                .on_hover_text("Double-click / Enter untuk memulihkan & membuka catatan");
            if click_resp.double_clicked() {
                actions.open_and_focus_note = Some(note.id.clone());
            }

            if !note.tags.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &note.tags {
                        let is_sel = selected_tag.as_deref() == Some(tag.as_str());
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(format!("#{tag}"))
                                        .size(10.0)
                                        .color(if is_sel {
                                            Color32::WHITE
                                        } else {
                                            Color32::from_rgb(0x45, 0x5A, 0x64)
                                        }),
                                )
                                .fill(if is_sel {
                                    Color32::from_rgb(0x37, 0x47, 0x4F)
                                } else {
                                    Color32::from_rgb(0xEC, 0xEF, 0xF1)
                                })
                                .min_size(Vec2::new(24.0, 17.0)),
                            )
                            .clicked()
                        {
                            *selected_tag = if is_sel { None } else { Some(tag.clone()) };
                        }
                    }
                });
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Unarchive")
                                .size(11.0)
                                .color(Color32::from_rgb(0x2E, 0x7D, 0x32)),
                        )
                        .min_size(Vec2::new(70.0, 22.0)),
                    )
                    .clicked()
                {
                    actions.unarchive_note = Some(note.id.clone());
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if paint_trash_button(ui, "Pindahkan ke Trash").clicked() {
                        actions.soft_delete_note = Some(note.id.clone());
                    }
                });
            });

            click_resp
        });

    paint_card_accent(ui, card_resp.response.rect, accent.gamma_multiply(0.75));
    card_resp.inner
}

fn render_trash_card(
    ui: &mut egui::Ui,
    note: &Note,
    theme: &NoteTheme,
    search_query: &str,
    is_selected: bool,
    confirm_delete_id: &mut Option<String>,
    actions: &mut MainPanelActions,
) -> egui::Response {
    let accent = parse_hex_color(&theme.header_hex);
    let card_border = if is_selected {
        Color32::from_rgb(0x19, 0x76, 0xD2)
    } else {
        Color32::from_rgb(0xE0, 0xE0, 0xE0)
    };
    let border_width = if is_selected { 1.8_f32 } else { 1.0_f32 };
    let title_color = Color32::from_rgb(0x44, 0x44, 0x44);
    let preview_color = Color32::from_rgb(0x70, 0x70, 0x70);
    let highlight_bg = Color32::from_rgb(0xFF, 0xEC, 0x8B);

    let card_resp = egui::Frame::new()
        .fill(Color32::from_rgb(0xFA, 0xFA, 0xFA))
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(border_width, card_border))
        .inner_margin(egui::Margin {
            left: 10,
            right: 10,
            top: 10,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            let content_resp = ui
                .vertical(|ui| {
                    ui.horizontal(|ui| {
                        let title_text = if note.title.trim().is_empty() {
                            "Tanpa Judul"
                        } else {
                            note.title.trim()
                        };
                        let title_max_w = (ui.available_width() - 95.0).max(50.0);
                        let title_job = build_highlighted_layout_job(
                            &truncate_chars(title_text, 24),
                            search_query,
                            13.0,
                            true,
                            title_color,
                            highlight_bg,
                        );
                        ui.add_sized([title_max_w, 18.0], egui::Label::new(title_job).truncate());

                        if let Some(deleted_at) = note.deleted_at.as_deref() {
                            let short_date: String = deleted_at.chars().take(10).collect();
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(short_date)
                                            .size(10.0)
                                            .color(Color32::from_rgb(0x88, 0x88, 0x88)),
                                    );
                                },
                            );
                        }
                    });

                    ui.add_space(4.0);
                    let preview_job = build_highlighted_layout_job(
                        &note_preview_text(note),
                        search_query,
                        11.5,
                        false,
                        preview_color,
                        highlight_bg,
                    );
                    ui.label(preview_job);
                })
                .response;

            let click_resp =
                ui.interact(content_resp.rect, ui.id().with(("trash_sel", &note.id)), Sense::click());

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new("Restore")
                                .size(11.0)
                                .color(Color32::from_rgb(0x2E, 0x7D, 0x32)),
                        )
                        .min_size(Vec2::new(56.0, 22.0)),
                    )
                    .clicked()
                {
                    actions.restore_note = Some(note.id.clone());
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_confirming = confirm_delete_id.as_deref() == Some(note.id.as_str());
                    if is_confirming {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Batal").size(11.0).color(title_color),
                                )
                                .min_size(Vec2::new(42.0, 22.0)),
                            )
                            .clicked()
                        {
                            *confirm_delete_id = None;
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Hapus?").size(11.0).color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(0xC6, 0x28, 0x28))
                                .min_size(Vec2::new(50.0, 22.0)),
                            )
                            .clicked()
                        {
                            actions.delete_note_forever = Some(note.id.clone());
                            *confirm_delete_id = None;
                        }
                    } else if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("Delete Forever")
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xC6, 0x28, 0x28)),
                            )
                            .min_size(Vec2::new(86.0, 22.0)),
                        )
                        .clicked()
                    {
                        *confirm_delete_id = Some(note.id.clone());
                    }
                });
            });

            click_resp
        });

    paint_card_accent(ui, card_resp.response.rect, accent.gamma_multiply(0.55));
    card_resp.inner
}

fn paint_card_accent(ui: &mut egui::Ui, card_rect: Rect, accent: Color32) {
    let accent_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), 4.0));
    ui.painter().rect_filled(
        accent_rect,
        CornerRadius {
            nw: 6,
            ne: 6,
            sw: 0,
            se: 0,
        },
        accent,
    );
}

fn paint_count_pill(ui: &mut egui::Ui, count: usize) {
    let text = count.to_string();
    egui::Frame::new()
        .fill(Color32::from_rgb(0xDF, 0xDF, 0xDF))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(10.5)
                    .color(Color32::from_rgb(0x44, 0x44, 0x44)),
            );
        });
}

fn paint_status_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(10.0).color(fg));
        });
}

fn paint_new_note_button(ui: &mut egui::Ui, text_color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text("Catatan baru (Ctrl+Alt+N)");

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), text_color.gamma_multiply(0.12));
    }

    let c = rect.center();
    let stroke = Stroke::new(1.7_f32, text_color.gamma_multiply(0.85));
    ui.painter()
        .line_segment([Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)], stroke);

    resp
}

fn paint_search_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
    let c = Pos2::new(rect.center().x - 1.5, rect.center().y - 1.5);
    let stroke = Stroke::new(1.4_f32, color);
    ui.painter().circle_stroke(c, 4.0, stroke);
    ui.painter().line_segment(
        [
            Pos2::new(c.x + 2.8, c.y + 2.8),
            Pos2::new(rect.right() - 1.5, rect.bottom() - 1.5),
        ],
        stroke,
    );
}

fn paint_trash_button(ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(211, 47, 47, 36),
        );
    }

    let c = rect.center();
    let color = if resp.hovered() {
        Color32::from_rgb(0xC6, 0x28, 0x28)
    } else {
        Color32::from_rgb(0x75, 0x75, 0x75)
    };
    let stroke = Stroke::new(1.3_f32, color);

    ui.painter()
        .line_segment([Pos2::new(c.x - 5.0, c.y - 3.5), Pos2::new(c.x + 5.0, c.y - 3.5)], stroke);
    ui.painter()
        .line_segment([Pos2::new(c.x - 2.0, c.y - 5.5), Pos2::new(c.x + 2.0, c.y - 5.5)], stroke);
    ui.painter().rect_stroke(
        Rect::from_min_max(Pos2::new(c.x - 3.8, c.y - 2.0), Pos2::new(c.x + 3.8, c.y + 5.5)),
        CornerRadius::same(1),
        stroke,
        egui::StrokeKind::Inside,
    );

    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_matches_query_checks_title_content_tags_and_checklist() {
        let mut note = Note::new("yellow", 0);
        note.title = String::from("Daftar Belanja");
        note.content = String::from("Beli susu di minimarket");
        note.add_tag("harian");
        note.add_checklist_item("Kopi Arabika");

        assert!(note_matches_query(&note, ""));
        assert!(note_matches_query(&note, "   "));
        assert!(note_matches_query(&note, "belanja"));
        assert!(note_matches_query(&note, "MINIMARKET"));
        assert!(note_matches_query(&note, "arabika"));
        assert!(note_matches_query(&note, "harian"));
        assert!(note_matches_query(&note, "#hari"));
        assert!(!note_matches_query(&note, "laptop"));
    }

    #[test]
    fn build_highlighted_layout_job_marks_case_insensitive_and_utf8_matches() {
        let job = build_highlighted_layout_job(
            "Halo Rust dan rustacean!",
            "RUST",
            12.0,
            false,
            Color32::BLACK,
            Color32::YELLOW,
        );
        assert_eq!(job.text, "Halo Rust dan rustacean!");
        assert_eq!(job.sections.len(), 5);
        assert_eq!(job.sections[1].format.background, Color32::YELLOW);
        assert_eq!(job.sections[3].format.background, Color32::YELLOW);

        // Handles multibyte UTF-8 text around matches safely
        let utf8_job = build_highlighted_layout_job(
            "Catatan 🚀 belanja kopi",
            "BELANJA",
            12.0,
            false,
            Color32::BLACK,
            Color32::YELLOW,
        );
        assert_eq!(utf8_job.sections.len(), 3);
        assert_eq!(utf8_job.sections[1].format.background, Color32::YELLOW);
    }

    #[test]
    fn note_preview_text_formats_lines_and_checklist_fallback() {
        let mut note = Note::new("blue", 0);
        note.content = String::from("\nBaris pertama\n\nBaris kedua\nBaris ketiga");
        assert_eq!(note_preview_text(&note), "Baris pertama\nBaris kedua");

        let mut checklist_only = Note::new("green", 0);
        checklist_only.content.clear();
        let id1 = checklist_only.add_checklist_item("Item satu").id.clone();
        checklist_only.add_checklist_item("Item dua");
        checklist_only.toggle_checklist_item(&id1);
        assert_eq!(
            note_preview_text(&checklist_only),
            "[x] Item satu\n[ ] Item dua"
        );

        let empty = Note::new("pink", 0);
        assert_eq!(note_preview_text(&empty), "Catatan kosong");
    }
}
