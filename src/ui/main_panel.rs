use std::collections::BTreeSet;

use eframe::egui;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Modifiers, Pos2, Rect, RichText,
    Sense, Stroke, TextFormat, Vec2,
};
use uuid::Uuid;

use crate::clipboard::ClipboardHistory;
use crate::models::{Note, NoteTemplate, NoteTheme, format_reminder_local};
use crate::ui::note_window::{
    handle_frameless_resize, paint_close_button_with_tooltip, paint_drag_grip,
};
use crate::ui::theme::{
    PanelColors, bold_font, color_to_hex, contrasting_text_hex, is_builtin_theme_id,
    normalize_hex_color, parse_hex_color, readable_text, resolve_theme, style_surface,
};

pub const MAIN_PANEL_DEFAULT_WIDTH: f32 = 340.0;
pub const MAIN_PANEL_DEFAULT_HEIGHT: f32 = 500.0;
pub const MAIN_PANEL_MIN_WIDTH: f32 = 270.0;
pub const MAIN_PANEL_MIN_HEIGHT: f32 = 340.0;

const HEADER_HEIGHT: f32 = 48.0;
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
    let mut job = egui::text::LayoutJob {
        halign: Align::LEFT,
        justify: false,
        ..Default::default()
    };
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
        format!("{prefix}…")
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

    let colors = PanelColors::new(ctx.style().visuals.dark_mode);
    let text_color = colors.ink;
    let border_color = colors.line;
    let active_count = notes.iter().filter(|n| n.is_active()).count();
    let archive_count = notes
        .iter()
        .filter(|n| !n.is_trashed() && n.is_archived)
        .count();
    let trash_count = notes.iter().filter(|n| n.is_trashed()).count();

    let panel_frame = egui::Frame::new()
        .fill(colors.canvas)
        .inner_margin(0.0)
        .stroke(Stroke::new(1.0_f32, border_color));

    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ctx, |ui| {
            style_surface(ui, colors.ink);
            let full_rect = ui.max_rect();
            handle_frameless_resize(ctx, ui, full_rect, false);

            // 1. Custom Draggable Header
            let header_rect =
                Rect::from_min_size(full_rect.min, Vec2::new(full_rect.width(), HEADER_HEIGHT));
            ui.painter().rect_filled(header_rect, 0.0, colors.surface);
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
                    ui.add_space(12.0);
                    paint_drag_grip(ui, text_color);
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Tempelin")
                                .font(bold_font(17.0))
                                .color(colors.ink),
                        )
                        .selectable(false),
                    );
                    if header_rect.width() >= 316.0 && active_count < 1000 {
                        paint_status_badge(ui, &active_count.to_string(), colors.accent);
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.0);
                        actions.close_panel =
                            paint_close_button_with_tooltip(ui, text_color, "Tutup Notes Manager")
                                .clicked();
                        ui.menu_button(RichText::new("•••").size(12.0), |ui| {
                            ui.label(RichText::new("Template catatan").font(bold_font(12.0)));
                            for &template in NoteTemplate::all() {
                                if ui.button(template.label()).clicked() {
                                    actions.new_note_template = Some(template);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("Pengaturan").font(bold_font(12.0)));
                            if let Some(path) = backup_dir {
                                ui.label("Folder backup");
                                ui.label(egui::RichText::new(path).small())
                                    .on_hover_text(path);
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
                        })
                        .response
                        .on_hover_text("Template & pengaturan backup");
                        let new_note = egui::Button::new(
                            RichText::new("+ New Note")
                                .font(bold_font(12.0))
                                .color(colors.on_accent),
                        )
                        .fill(colors.accent)
                        .corner_radius(8)
                        .min_size(Vec2::new(88.0, 28.0));
                        if ui
                            .add(new_note)
                            .on_hover_text("Catatan baru (Ctrl+Alt+N)")
                            .clicked()
                        {
                            actions.new_note_template = Some(NoteTemplate::Blank);
                        }
                    });
                });
            });

            // 2. Body: Tabs + Search Bar + Tag Chips + Scrollable List + Footer
            let body_rect = Rect::from_min_max(
                Pos2::new(full_rect.left(), header_rect.bottom()),
                full_rect.max,
            )
            .shrink2(Vec2::new(12.0, 8.0));

            ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let previous_tab = *active_tab;
                render_tab_bar(
                    ui,
                    colors,
                    active_tab,
                    active_count,
                    archive_count,
                    trash_count,
                    selected_idx,
                    confirm_delete_id,
                    confirm_empty_trash,
                );
                if *active_tab != previous_tab {
                    custom_theme_draft.open = false;
                }
                ui.add_space(8.0);

                let tab = *active_tab;
                let viewing_clipboard = tab == MainPanelTab::Clipboard;
                let available_tags: Vec<&String> = notes
                    .iter()
                    .filter(|note| match tab {
                        MainPanelTab::Notes => note.is_active(),
                        MainPanelTab::Archive => !note.is_trashed() && note.is_archived,
                        MainPanelTab::Trash | MainPanelTab::Clipboard => false,
                    })
                    .flat_map(|note| &note.tags)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if !viewing_clipboard
                    && let Some(tag) = selected_tag.as_deref()
                    && !available_tags.iter().any(|t| t.as_str() == tag)
                {
                    *selected_tag = None;
                }

                // Consume navigation before the single-line editor handles Enter.
                let keys = if !custom_theme_draft.open && !viewing_clipboard {
                    ctx.input_mut(|i| {
                        (
                            i.consume_key(Modifiers::NONE, Key::ArrowDown),
                            i.consume_key(Modifiers::NONE, Key::ArrowUp),
                            i.consume_key(Modifiers::NONE, Key::Enter),
                            i.consume_key(Modifiers::NONE, Key::Escape),
                        )
                    })
                } else {
                    (false, false, false, false)
                };
                if !viewing_clipboard && !custom_theme_draft.open {
                    if render_search_bar(ctx, ui, search_query, just_opened, colors) {
                        *selected_idx = 0;
                    }
                    ui.add_space(8.0);
                    if !available_tags.is_empty() {
                        if render_tag_filter_bar(ui, &available_tags, selected_tag, colors) {
                            *selected_idx = 0;
                        }
                        ui.add_space(8.0);
                    }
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
                    filtered_indices
                        .sort_by(|&a, &b| notes[b].deleted_at.cmp(&notes[a].deleted_at));
                } else {
                    filtered_indices
                        .sort_by(|&a, &b| notes[b].updated_at.cmp(&notes[a].updated_at));
                }

                if filtered_indices.is_empty() {
                    *selected_idx = 0;
                } else if *selected_idx >= filtered_indices.len() {
                    *selected_idx = filtered_indices.len() - 1;
                }

                // Keyboard-first navigation (Up/Down/Enter/Esc) when custom theme editor is closed.
                let mut nav_moved = false;
                if !custom_theme_draft.open && !viewing_clipboard {
                    let (down, up, enter, esc) = keys;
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

                if can_undo_trash {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Dipindahkan ke Trash").size(12.0));
                        actions.undo_trash = ui.button("Undo").clicked();
                    });
                    ui.add_space(4.0);
                }

                if *active_tab == MainPanelTab::Trash && trash_count > 0 && !custom_theme_draft.open
                {
                    render_trash_toolbar(ui, confirm_empty_trash, &mut actions, colors);
                    ui.add_space(4.0);
                }

                let footer_reserve = if status_message.is_some() { 60.0 } else { 40.0 };
                let list_height = (ui.available_height() - footer_reserve).max(20.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), list_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(list_height);
                        ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                        ui.spacing_mut().item_spacing.y = 4.0;
                        if viewing_clipboard {
                            render_clipboard(ui, clipboard, &mut actions, colors);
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
                                        colors,
                                    );
                                });
                            return;
                        }

                        if filtered_indices.is_empty() {
                            let (title, detail) =
                                if !search_query.trim().is_empty() || selected_tag.is_some() {
                                    ("Tidak ada hasil", "Coba kata lain atau hapus filter.")
                                } else if tab == MainPanelTab::Trash {
                                    ("Trash kosong", "Catatan yang dihapus akan muncul di sini.")
                                } else if tab == MainPanelTab::Archive {
                                    ("Arsip kosong", "Gunakan Archive untuk menyimpan catatan.")
                                } else {
                                    ("Belum ada catatan", "Klik + New Note untuk mulai menulis.")
                                };
                            empty_state(ui, title, detail, colors);
                            return;
                        }

                        egui::ScrollArea::vertical()
                            .id_salt(("notes_list_scroll", tab as u8))
                            .min_scrolled_height(0.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width((ui.available_width() - 4.0).max(1.0));
                                ui.spacing_mut().item_spacing.y = 8.0;
                                for (list_pos, idx) in filtered_indices.into_iter().enumerate() {
                                    let note = &notes[idx];
                                    let theme = resolve_theme(themes, &note.theme_id);
                                    let accent = parse_hex_color(&theme.header_hex);
                                    let is_selected = list_pos == *selected_idx;
                                    let card_resp = render_note_card(
                                        ui,
                                        note,
                                        accent,
                                        colors,
                                        tab,
                                        search_query,
                                        selected_tag,
                                        is_selected,
                                        confirm_delete_id,
                                        &mut actions,
                                    );
                                    if card_resp.clicked() {
                                        *selected_idx = list_pos;
                                    }
                                    if is_selected && nav_moved {
                                        card_resp.scroll_to_me(Some(egui::Align::Center));
                                    }
                                }
                            });
                    },
                );

                ui.add_space(8.0);
                if let Some(msg) = status_message {
                    ui.add(
                        egui::Label::new(RichText::new(msg).size(11.0).color(colors.muted))
                            .halign(Align::LEFT)
                            .truncate(),
                    )
                    .on_hover_text(msg);
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = Vec2::new(6.0, 4.0);
                    ui.menu_button("Export", |ui| {
                        if ui
                            .button("Export JSON")
                            .on_hover_text("Backup semua catatan")
                            .clicked()
                        {
                            actions.export_json = true;
                            ui.close_menu();
                        }
                        if ui
                            .button("Export MD")
                            .on_hover_text("Catatan aktif dalam Markdown")
                            .clicked()
                        {
                            actions.export_markdown = true;
                            ui.close_menu();
                        }
                    });
                    actions.import_json = ui
                        .button("Import")
                        .on_hover_text("Gabungkan backup JSON")
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let theme_btn = egui::Button::new(RichText::new("Tema").size(12.0).color(
                            if custom_theme_draft.open {
                                colors.on_accent
                            } else {
                                colors.accent
                            },
                        ))
                        .fill(if custom_theme_draft.open {
                            colors.accent
                        } else {
                            colors.accent.gamma_multiply(0.09)
                        });
                        if ui
                            .add(theme_btn)
                            .on_hover_text("Kelola tema kustom")
                            .clicked()
                        {
                            custom_theme_draft.open = !custom_theme_draft.open;
                            custom_theme_draft.error = None;
                            if custom_theme_draft.open && viewing_clipboard {
                                *active_tab = MainPanelTab::Notes;
                            }
                        }
                    });
                });
            });
        });

    actions
}

fn render_clipboard(
    ui: &mut egui::Ui,
    history: &ClipboardHistory,
    actions: &mut MainPanelActions,
    colors: PanelColors,
) {
    history.set_visible(true);
    let items = history.items();
    if items.is_empty() {
        empty_state(
            ui,
            "Clipboard kosong",
            "Salin teks untuk melihat riwayatnya.",
            colors,
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("clipboard_history")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for text in items.iter() {
                card_frame(colors, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(truncate_chars(text, 180));
                    ui.horizontal(|ui| {
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        if ui.button("Save as Note").clicked() {
                            actions.clipboard_note = Some(text.clone());
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_tab_bar(
    ui: &mut egui::Ui,
    colors: PanelColors,
    active_tab: &mut MainPanelTab,
    active_count: usize,
    archive_count: usize,
    trash_count: usize,
    selected_idx: &mut usize,
    confirm_delete_id: &mut Option<String>,
    confirm_empty_trash: &mut bool,
) {
    let tabs = [
        (MainPanelTab::Notes, "Notes", Some(active_count)),
        (MainPanelTab::Archive, "Archive", Some(archive_count)),
        (MainPanelTab::Trash, "Trash", Some(trash_count)),
        (MainPanelTab::Clipboard, "Clipboard", None),
    ];
    let width = ui.available_width() / tabs.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (tab, label, count) in tabs {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
            if resp.clicked() && *active_tab != tab {
                *active_tab = tab;
                *selected_idx = 0;
                *confirm_delete_id = None;
                *confirm_empty_trash = false;
            }
            let active = *active_tab == tab;
            if resp.hovered() || resp.has_focus() {
                ui.painter()
                    .rect_filled(rect.shrink(2.0), 6, colors.accent.gamma_multiply(0.08));
            }
            let size = if width < 68.0 { 11.0 } else { 12.0 };
            let font = if active {
                bold_font(size)
            } else {
                FontId::proportional(size)
            };
            let ink = if active { colors.accent } else { colors.muted };
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, label, font, ink);
            if active {
                let bar = Rect::from_center_size(
                    rect.center_bottom() - Vec2::new(0.0, 1.0),
                    Vec2::new(width - 16.0, 2.0),
                );
                ui.painter().rect_filled(bar, 1, colors.accent);
            }
            if let Some(count) = count {
                resp.on_hover_text(format!("{count} catatan"));
            }
        }
    });
}

fn empty_state(ui: &mut egui::Ui, title: &str, detail: &str, colors: PanelColors) {
    ui.add_space(((ui.available_height() - 60.0) * 0.4).max(0.0));
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).font(bold_font(15.0)).color(colors.ink));
        ui.label(RichText::new(detail).size(12.0).color(colors.muted));
    });
}

fn tag_chip(ui: &mut egui::Ui, label: &str, selected: bool, colors: PanelColors) -> bool {
    let ink = if selected {
        colors.on_accent
    } else {
        colors.accent
    };
    let bg = if selected {
        colors.accent
    } else {
        colors.accent.gamma_multiply(0.08)
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).color(ink))
            .fill(bg)
            .corner_radius(8)
            .truncate(),
    )
    .clicked()
}

fn render_tag_filter_bar(
    ui: &mut egui::Ui,
    tags: &[&String],
    selected_tag: &mut Option<String>,
    colors: PanelColors,
) -> bool {
    let mut changed = false;
    egui::ScrollArea::horizontal()
        .id_salt("main_panel_tag_chips")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if tag_chip(ui, "Semua", selected_tag.is_none(), colors) {
                    *selected_tag = None;
                    changed = true;
                }
                for &tag in tags {
                    let selected = selected_tag.as_ref() == Some(tag);
                    if tag_chip(ui, &format!("#{tag}"), selected, colors) {
                        *selected_tag = (!selected).then(|| tag.clone());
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
    colors: PanelColors,
) {
    let text_color = colors.ink;
    card_frame(colors, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Tema Kustom Baru")
                    .font(bold_font(12.5))
                    .color(text_color),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Tutup").clicked() {
                    draft.open = false;
                    draft.error = None;
                }
            });
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Nama:").size(11.5).color(text_color));
            ui.add(egui::TextEdit::singleline(&mut draft.name).hint_text("Mis. Lavender Pastel"));
        });
        ui.add_space(4.0);

        render_hex_color_row(ui, "Background", &mut draft.bg_hex, text_color);
        ui.add_space(4.0);
        render_hex_color_row(ui, "Header", &mut draft.header_hex, text_color);
        ui.add_space(4.0);
        render_hex_color_row(ui, "Teks", &mut draft.text_hex, text_color);

        ui.add_space(4.0);
        if ui.button("Auto Kontras Teks").clicked()
            && let Some(bg_norm) = normalize_hex_color(&draft.bg_hex)
        {
            let bg = parse_hex_color(&bg_norm);
            draft.text_hex = contrasting_text_hex(bg);
        }

        // Live swatch preview
        let prev_bg = parse_hex_color(&draft.bg_hex);
        let prev_hdr = parse_hex_color(&draft.header_hex);
        let preferred = parse_hex_color(&draft.text_hex);
        let prev_txt = readable_text(prev_bg, preferred);
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(prev_bg)
            .corner_radius(CornerRadius::same(4))
            .stroke(Stroke::new(1.0_f32, prev_txt.gamma_multiply(0.16)))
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
                                .font(bold_font(11.0))
                                .color(readable_text(prev_hdr, preferred)),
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
                    .color(colors.danger),
            );
        }

        ui.add_space(4.0);
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new("Simpan Tema")
                        .font(bold_font(11.5))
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
                    draft.error =
                        Some("Masukkan warna hex 6 digit yang valid (mis. #FFF59D).".to_owned());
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
                    .font(bold_font(11.0))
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
                    ui.label(
                        egui::RichText::new(&theme.name)
                            .size(11.0)
                            .color(text_color),
                    );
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

fn render_hex_color_row(ui: &mut egui::Ui, label: &str, hex: &mut String, text_color: Color32) {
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
        ui.add(
            egui::TextEdit::singleline(hex)
                .horizontal_align(Align::LEFT)
                .desired_width(88.0)
                .hint_text("#RRGGBB"),
        );
    });
}

fn render_trash_toolbar(
    ui: &mut egui::Ui,
    confirm: &mut bool,
    actions: &mut MainPanelActions,
    colors: PanelColors,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if *confirm {
                "Hapus semua?"
            } else {
                "Dihapus setelah 30 hari"
            })
            .size(11.0)
            .color(colors.muted),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            if *confirm {
                if ui.button("Batal").clicked() {
                    *confirm = false;
                }
                if ui
                    .button(RichText::new("Hapus").color(colors.danger))
                    .clicked()
                {
                    actions.empty_trash = true;
                    *confirm = false;
                }
            } else if ui
                .button(RichText::new("Empty Trash").size(12.0).color(colors.danger))
                .clicked()
            {
                *confirm = true;
            }
        });
    });
}

fn render_search_bar(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    query: &mut String,
    just_opened: &mut bool,
    colors: PanelColors,
) -> bool {
    let id = ui.id().with("main_panel_search_input");
    if *just_opened {
        ctx.memory_mut(|m| m.request_focus(id));
        *just_opened = false;
    }
    let border = if ctx.memory(|m| m.has_focus(id)) {
        colors.accent.gamma_multiply(0.65)
    } else {
        colors.line
    };
    egui::Frame::new()
        .fill(colors.surface)
        .corner_radius(8)
        .stroke(Stroke::new(1.0_f32, border))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                paint_search_icon(ui, colors.muted);
                ui.add_space(4.0);
                let reserve = if query.is_empty() { 0.0 } else { 28.0 };
                let response = ui.add(
                    egui::TextEdit::singleline(query)
                        .id(id)
                        .margin(0)
                        .frame(false)
                        .font(FontId::proportional(13.0))
                        .horizontal_align(Align::LEFT)
                        .desired_width(ui.available_width() - reserve)
                        .text_color(colors.ink)
                        .hint_text(
                            RichText::new("Cari catatan, tag, atau tugas…")
                                .size(12.0)
                                .color(colors.muted),
                        ),
                );
                if !query.is_empty()
                    && paint_close_button_with_tooltip(ui, colors.muted, "Hapus pencarian")
                        .clicked()
                {
                    query.clear();
                    response.request_focus();
                    true
                } else {
                    response.changed()
                }
            })
            .inner
        })
        .inner
}

fn card_frame(colors: PanelColors, selected: bool) -> egui::Frame {
    let line = if selected {
        colors.accent.gamma_multiply(0.52)
    } else {
        colors.line
    };
    egui::Frame::new()
        .fill(colors.surface)
        .corner_radius(12)
        .stroke(Stroke::new(1.0_f32, line))
        .inner_margin(egui::Margin::symmetric(12, 8))
}

#[allow(clippy::too_many_arguments)]
fn render_note_card(
    ui: &mut egui::Ui,
    note: &Note,
    accent: Color32,
    colors: PanelColors,
    tab: MainPanelTab,
    query: &str,
    selected_tag: &mut Option<String>,
    selected: bool,
    confirm_delete_id: &mut Option<String>,
    actions: &mut MainPanelActions,
) -> egui::Response {
    let highlight = Color32::from_rgb(255, 231, 139);
    let card = card_frame(colors, selected).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().button_padding = Vec2::new(6.0, 4.0);
        let body = ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            let title = if note.title.trim().is_empty() {
                "Tanpa Judul"
            } else {
                note.title.trim()
            };
            let job = build_highlighted_layout_job(title, query, 14.0, true, colors.ink, highlight);
            ui.add(
                egui::Label::new(job)
                    .halign(Align::LEFT)
                    .truncate()
                    .selectable(false),
            );

            // Apply privacy to archived and trashed cards too.
            if note.is_privacy_blur {
                ui.label(
                    RichText::new("•••••  Mode privasi")
                        .size(12.0)
                        .color(colors.muted),
                );
            } else {
                let preview = note_preview_text(note);
                let mut job = build_highlighted_layout_job(
                    &preview,
                    query,
                    12.0,
                    false,
                    colors.muted,
                    highlight,
                );
                job.wrap.max_rows = 2;
                ui.add(
                    egui::Label::new(job)
                        .halign(Align::LEFT)
                        .wrap()
                        .selectable(false),
                );
            }

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 16.0;
                if tab == MainPanelTab::Notes {
                    if note.is_visible {
                        paint_status_badge(ui, "Visible", colors.success);
                    } else {
                        paint_status_badge(ui, "Hidden", colors.muted);
                    }
                    if note.is_pinned {
                        paint_status_badge(ui, "Pinned", colors.accent);
                    }
                    if note.is_locked {
                        paint_status_badge(ui, "Locked", colors.muted);
                    }
                    if note.is_click_through {
                        paint_status_badge(ui, "Ghost", colors.accent);
                    }
                    if note.is_privacy_blur {
                        paint_status_badge(ui, "Blur", colors.muted);
                    }
                } else if tab == MainPanelTab::Archive {
                    paint_status_badge(ui, "Archive", colors.muted);
                } else if let Some(date) = &note.deleted_at {
                    let date: String = date.chars().take(10).collect();
                    paint_status_badge(ui, &date, colors.muted);
                }
                if !note.checklist.is_empty() && !note.is_privacy_blur {
                    let done = note.checklist.iter().filter(|item| item.is_checked).count();
                    paint_status_badge(
                        ui,
                        &format!("{done}/{} tugas", note.checklist.len()),
                        colors.accent,
                    );
                }
                if !note.images.is_empty() {
                    paint_status_badge(ui, &format!("{} gambar", note.images.len()), colors.muted);
                }
            });
            if let Some(process) = &note.pinned_process {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Aplikasi · {process}"))
                            .size(11.0)
                            .color(colors.muted),
                    )
                    .halign(Align::LEFT)
                    .truncate(),
                );
            }
            if let Some(updated) = note.reminder_at.as_deref().and_then(format_reminder_local) {
                ui.label(
                    RichText::new(format!("Pengingat · {updated}"))
                        .size(11.0)
                        .color(colors.accent),
                );
            }
        });
        let response = ui.interact(
            body.response.rect,
            ui.id().with(("note_card", &note.id)),
            Sense::click(),
        );
        if tab != MainPanelTab::Trash && response.double_clicked() {
            actions.open_and_focus_note = Some(note.id.clone());
        }
        if tab != MainPanelTab::Trash && !note.tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for tag in &note.tags {
                    let active = selected_tag.as_ref() == Some(tag);
                    if tag_chip(ui, &format!("#{tag}"), active, colors) {
                        *selected_tag = (!active).then(|| tag.clone());
                    }
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().interact_size.y = 24.0;
            match tab {
                MainPanelTab::Notes => {
                    let toggle = if note.is_visible { "Hide" } else { "Show" };
                    if ui.button(RichText::new(toggle).size(12.0)).clicked() {
                        actions.toggle_note_visibility = Some(note.id.clone());
                    }
                    let ghost = RichText::new("Ghost").size(12.0);
                    let ghost = if note.is_click_through {
                        egui::Button::new(ghost.color(colors.on_accent)).fill(colors.accent)
                    } else {
                        egui::Button::new(ghost)
                    };
                    if ui
                        .add(ghost)
                        .on_hover_text("Ghost Mode · teruskan klik ke jendela di bawah")
                        .clicked()
                    {
                        actions.toggle_click_through = Some(note.id.clone());
                    }
                    if ui
                        .button(RichText::new("Archive").size(12.0))
                        .on_hover_text("Arsipkan catatan")
                        .clicked()
                    {
                        actions.archive_note = Some(note.id.clone());
                    }
                }
                MainPanelTab::Archive => {
                    if ui
                        .button(RichText::new("Unarchive").size(12.0).color(colors.accent))
                        .clicked()
                    {
                        actions.unarchive_note = Some(note.id.clone());
                    }
                }
                MainPanelTab::Trash => {
                    if ui
                        .button(RichText::new("Restore").size(12.0).color(colors.success))
                        .clicked()
                    {
                        actions.restore_note = Some(note.id.clone());
                    }
                }
                MainPanelTab::Clipboard => unreachable!(),
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if tab != MainPanelTab::Trash {
                    if paint_trash_button(ui, "Pindahkan ke Trash", colors).clicked() {
                        actions.soft_delete_note = Some(note.id.clone());
                    }
                } else if confirm_delete_id.as_ref() == Some(&note.id) {
                    if ui.button("Batal").clicked() {
                        *confirm_delete_id = None;
                    }
                    if ui
                        .button(RichText::new("Hapus?").color(colors.danger))
                        .clicked()
                    {
                        actions.delete_note_forever = Some(note.id.clone());
                        *confirm_delete_id = None;
                    }
                } else if ui
                    .button(
                        RichText::new("Delete Forever")
                            .size(12.0)
                            .color(colors.danger),
                    )
                    .clicked()
                {
                    *confirm_delete_id = Some(note.id.clone());
                }
            });
        });
        response
    });

    let rect = card.response.rect;
    let stripe = Rect::from_min_max(
        rect.min + Vec2::new(1.0, 8.0),
        Pos2::new(rect.left() + 5.0, rect.bottom() - 8.0),
    );
    ui.painter().rect_filled(stripe, 2, accent);
    card.inner
}

fn paint_status_badge(ui: &mut egui::Ui, text: &str, ink: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.0), ink);
    let size = Vec2::new(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 6, ink.gamma_multiply(0.09));
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, ink);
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

fn paint_trash_button(ui: &mut egui::Ui, tooltip: &str, colors: PanelColors) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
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
        colors.danger
    } else {
        colors.muted
    };
    let stroke = Stroke::new(1.3_f32, color);

    ui.painter().line_segment(
        [
            Pos2::new(c.x - 5.0, c.y - 3.5),
            Pos2::new(c.x + 5.0, c.y - 3.5),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            Pos2::new(c.x - 2.0, c.y - 5.5),
            Pos2::new(c.x + 2.0, c.y - 5.5),
        ],
        stroke,
    );
    ui.painter().rect_stroke(
        Rect::from_min_max(
            Pos2::new(c.x - 3.8, c.y - 2.0),
            Pos2::new(c.x + 3.8, c.y + 5.5),
        ),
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
    fn compact_cards_keep_actions_in_bounds_and_respect_privacy_across_tabs() {
        let ctx = egui::Context::default();
        crate::ui::theme::configure_fonts(&ctx);
        let mut note = Note::new("blue", 0);
        note.content = "Isi pribadi".into();
        note.title = "Judul panjang ".repeat(12);
        note.is_privacy_blur = true;
        note.is_click_through = true;
        note.is_locked = true;
        note.is_pinned = true;
        let width = MAIN_PANEL_MIN_WIDTH - 30.0;
        for tab in [
            MainPanelTab::Notes,
            MainPanelTab::Archive,
            MainPanelTab::Trash,
        ] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 400.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let colors = PanelColors::new(true);
                            style_surface(ui, colors.ink);
                            render_note_card(
                                ui,
                                &note,
                                Color32::BLUE,
                                colors,
                                tab,
                                "",
                                &mut None,
                                true,
                                &mut None,
                                &mut MainPanelActions::default(),
                            );
                            assert!(ui.min_rect().width() <= width + 0.5);
                        });
                },
            );
            let mut masked = false;
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    let value = text.galley.text();
                    assert!(!value.contains(&note.content));
                    masked |= value.contains("Mode privasi");
                    assert!(
                        text.pos.x >= 0.0 && text.pos.x + text.galley.size().x <= width + 0.5,
                        "{value} exceeds the minimum card width"
                    );
                }
            }
            assert!(masked);
        }
    }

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
