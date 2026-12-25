//! Shared render path for root and child notes, including editing and image caches.

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::windows::{
    resolve_note_hwnd, sync_note_click_through, sync_note_opacity, sync_viewport_geometry,
};
use super::{COPY_FEEDBACK_DURATION, TempelinApp};
use crate::images::{
    import_image_bytes, import_image_file, load_color_image, try_paste_clipboard_image,
};
use crate::models::{Note, format_note_for_clipboard};
use crate::ui::note_window::{
    COLLAPSED_HEIGHT, DroppedImageInput, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH, NoteUiPanels,
    render_note_window,
};
use crate::ui::theme::resolve_theme;
use crate::win32;

#[derive(Debug, Default)]
pub(super) struct ViewportPassOutcome {
    pub(super) hide_requested: bool,
    pub(super) archive_requested: bool,
    pub(super) soft_delete_requested: bool,
    pub(super) open_main_panel: bool,
    pub(super) open_theme_creator: bool,
    pub(super) toggle_word_count: bool,
    pub(super) close_requested: bool,
    pub(super) remove_image: Option<String>,
}

pub(super) fn ensure_note_textures_loaded(
    ctx: &egui::Context,
    note: &Note,
    data_dir: &std::path::Path,
    loaded_textures: &mut HashMap<String, egui::TextureHandle>,
    missing_images: &mut HashSet<String>,
) {
    for rel_path in &note.images {
        if loaded_textures.contains_key(rel_path) || missing_images.contains(rel_path) {
            continue;
        }
        match load_color_image(data_dir, rel_path) {
            Ok(color_img) => {
                let tex = ctx.load_texture(rel_path, color_img, egui::TextureOptions::LINEAR);
                loaded_textures.insert(rel_path.clone(), tex);
            }
            Err(_) => {
                missing_images.insert(rel_path.clone());
            }
        }
    }
}

impl TempelinApp {
    pub(super) fn render_note_viewport(
        &mut self,
        vp_ctx: &egui::Context,
        index: usize,
        root_hwnd: Option<isize>,
        skip_geometry_sync: bool,
    ) -> ViewportPassOutcome {
        let note = &mut self.data.notes[index];
        let themes = &self.data.themes;
        let data_dir = &self.data_dir;
        let mut outcome = ViewportPassOutcome::default();
        if vp_ctx.input(|i| i.viewport().close_requested()) {
            outcome.close_requested = true;
        }

        let note_hwnd = resolve_note_hwnd(&note.id, root_hwnd, &mut self.child_hwnds);
        if !skip_geometry_sync {
            sync_viewport_geometry(
                vp_ctx,
                note,
                note_hwnd,
                &mut self.last_viewport_rects,
                &mut self.storage,
            );
        }

        let theme = resolve_theme(themes, &note.theme_id);
        let mut picker_open = self.theme_picker_open.contains(&note.id);
        let mut is_checklist_open = self
            .checklist_open
            .get(&note.id)
            .copied()
            .unwrap_or(!note.checklist.is_empty());
        let mut is_tag_open = self.tag_editor_open.contains(&note.id);
        let mut is_rem_open = self.reminder_editor_open.contains(&note.id);
        let mut is_app_open = self.app_pin_editor_open.contains(&note.id);
        let draft = self.checklist_drafts.entry(note.id.clone()).or_default();
        let tag_draft = self.tag_drafts.entry(note.id.clone()).or_default();
        let rem_draft = self.reminder_drafts.entry(note.id.clone()).or_default();
        let rem_error = self.reminder_errors.entry(note.id.clone()).or_default();
        let app_draft = self.app_pin_drafts.entry(note.id.clone()).or_default();
        let editor_state = self.editor_states.entry(note.id.clone()).or_default();
        let copied_recently = self
            .copied_feedback
            .get(&note.id)
            .is_some_and(|t| t.elapsed() < COPY_FEEDBACK_DURATION);

        let panels = NoteUiPanels {
            theme_picker_open: &mut picker_open,
            checklist_open: &mut is_checklist_open,
            checklist_draft: draft,
            tag_editor_open: &mut is_tag_open,
            tag_draft,
            reminder_editor_open: &mut is_rem_open,
            reminder_draft: rem_draft,
            reminder_error: rem_error,
            app_pin_editor_open: &mut is_app_open,
            app_pin_draft: app_draft,
            loaded_textures: &self.loaded_textures,
            editor_state,
            copied_recently,
            show_word_count: self.data.settings.show_word_count,
        };

        let actions = render_note_window(vp_ctx, note, themes, &theme, panels, self.font_caps);

        if picker_open {
            self.theme_picker_open.insert(note.id.clone());
        } else {
            self.theme_picker_open.remove(&note.id);
        }
        let default_open = !note.checklist.is_empty();
        if is_checklist_open == default_open {
            self.checklist_open.remove(&note.id);
        } else if self.checklist_open.get(&note.id) != Some(&is_checklist_open) {
            self.checklist_open
                .insert(note.id.clone(), is_checklist_open);
        }
        if is_tag_open {
            self.tag_editor_open.insert(note.id.clone());
        } else {
            self.tag_editor_open.remove(&note.id);
        }
        if is_rem_open {
            self.reminder_editor_open.insert(note.id.clone());
        } else {
            self.reminder_editor_open.remove(&note.id);
        }
        if is_app_open {
            self.app_pin_editor_open.insert(note.id.clone());
        } else {
            self.app_pin_editor_open.remove(&note.id);
        }

        if actions.changed {
            note.touch();
            self.storage.mark_dirty();
        }

        if actions.copy_requested {
            vp_ctx.copy_text(format_note_for_clipboard(note));
            self.copied_feedback.insert(note.id.clone(), Instant::now());
        }

        if actions.toggle_lock {
            note.is_locked = !note.is_locked;
            note.touch();
            self.storage.mark_dirty();
        }

        if actions.toggle_privacy_blur {
            note.is_privacy_blur = !note.is_privacy_blur;
            note.touch();
            self.storage.mark_dirty();
        }

        if actions.paste_image_requested
            && let Ok(Some(rel_path)) = try_paste_clipboard_image(data_dir)
        {
            self.missing_images.remove(&rel_path);
            note.add_image(rel_path);
            self.storage.mark_dirty();
        }

        for dropped in actions.dropped_images {
            let saved = match dropped {
                DroppedImageInput::Path(path) => import_image_file(data_dir, &path),
                DroppedImageInput::Bytes(bytes) => import_image_bytes(data_dir, &bytes),
            };
            if let Ok(rel_path) = saved {
                self.missing_images.remove(&rel_path);
                note.add_image(rel_path);
                self.storage.mark_dirty();
            }
        }

        if let Some(rel) = actions.remove_image
            && note.remove_image(&rel)
        {
            outcome.remove_image = Some(rel);
            self.storage.mark_dirty();
        }

        if actions.toggle_click_through {
            note.is_click_through = !note.is_click_through;
            note.touch();
            if let Some(h) = resolve_note_hwnd(&note.id, root_hwnd, &mut self.child_hwnds) {
                sync_note_click_through(
                    &note.id,
                    h,
                    note.is_click_through,
                    &mut self.applied_click_through,
                );
                sync_note_opacity(
                    &note.id,
                    h,
                    note.effective_opacity(),
                    &mut self.applied_opacities,
                );
            }
            self.storage.mark_dirty();
        } else if actions.opacity_changed.is_some()
            && let Some(h) = resolve_note_hwnd(&note.id, root_hwnd, &mut self.child_hwnds)
        {
            sync_note_opacity(
                &note.id,
                h,
                note.effective_opacity(),
                &mut self.applied_opacities,
            );
        }

        if let Some(theme_id) = actions.selected_theme_id {
            note.theme_id = theme_id;
            note.touch();
            self.storage.mark_dirty();
        }

        if actions.toggle_pin {
            note.is_pinned = !note.is_pinned;
            note.touch();
            let level = if note.is_pinned {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            if let Some(hwnd) = root_hwnd {
                win32::set_always_on_top(hwnd, note.is_pinned);
            }
            self.storage.mark_dirty();
        }

        if actions.toggle_collapse {
            note.is_collapsed = !note.is_collapsed;
            if note.is_collapsed {
                self.theme_picker_open.remove(&note.id);
                self.tag_editor_open.remove(&note.id);
                self.reminder_editor_open.remove(&note.id);
                self.app_pin_editor_open.remove(&note.id);
            }
            note.touch();

            let target_width = note.width.max(MIN_NOTE_WIDTH);
            let (min_h, target_h) = if note.is_collapsed {
                (COLLAPSED_HEIGHT, COLLAPSED_HEIGHT)
            } else {
                (MIN_NOTE_HEIGHT, note.height.max(MIN_NOTE_HEIGHT))
            };
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                MIN_NOTE_WIDTH,
                min_h,
            )));
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                target_width,
                target_h,
            )));
            self.last_viewport_rects.remove(&note.id);
            self.storage.mark_dirty();
        }

        outcome.hide_requested = actions.hide_note;
        outcome.archive_requested = actions.archive_note;
        outcome.soft_delete_requested = actions.soft_delete_note;
        outcome.open_main_panel = actions.open_main_panel;
        outcome.open_theme_creator = actions.open_theme_creator;
        outcome.toggle_word_count = actions.toggle_word_count;
        outcome
    }
}
