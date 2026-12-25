//! Actions gathered during a frame and applied only after every viewport has rendered.

use super::TempelinApp;
use super::note_view::ViewportPassOutcome;
use crate::images::delete_image_if_unreferenced;
use crate::models::now_iso8601;
use crate::storage::{
    export_notes_markdown, export_store_json, import_store_json, merge_imported_data,
};
use crate::ui::main_panel::MainPanelActions;
use crate::ui::quick_capture::QuickCaptureActions;
use eframe::egui;

#[derive(Default)]
pub(super) struct FrameActions {
    panel: MainPanelActions,
    pub(super) quick_capture: QuickCaptureActions,
    hide_note_ids: Vec<String>,
    archive_note_ids: Vec<String>,
    removed_images: Vec<String>,
    open_main_panel: bool,
    open_theme_creator: bool,
    toggle_word_count: bool,
}

impl FrameActions {
    pub(super) fn record_panel(&mut self, mut panel: MainPanelActions) {
        if let Some(id) = panel.archive_note.take() {
            self.archive_note_ids.push(id);
        }
        self.panel = panel;
    }

    pub(super) fn record_note(&mut self, id: &str, outcome: ViewportPassOutcome) {
        if outcome.close_requested || outcome.hide_requested {
            self.hide_note_ids.push(id.to_owned());
        }
        if outcome.archive_requested {
            self.archive_note_ids.push(id.to_owned());
        }
        // A single undo slot means the first trash request wins, panel before notes.
        if outcome.soft_delete_requested && self.panel.soft_delete_note.is_none() {
            self.panel.soft_delete_note = Some(id.to_owned());
        }
        self.open_main_panel |= outcome.open_main_panel;
        self.open_theme_creator |= outcome.open_theme_creator;
        self.toggle_word_count |= outcome.toggle_word_count;
        if let Some(path) = outcome.remove_image {
            self.removed_images.push(path);
        }
    }
}

impl TempelinApp {
    pub(super) fn apply_actions(&mut self, ctx: &egui::Context, actions: FrameActions) {
        let panel = actions.panel;
        let mut needs_reconcile = false;

        if let Some(text) = panel.clipboard_note {
            self.spawn_note_from_text(ctx, "Catatan Clipboard", text);
        }
        if panel.choose_backup_dir {
            let mut dialog = rfd::FileDialog::new().set_title("Pilih Folder Backup Tempelin");
            if let Some(directory) = &self.data.settings.backup_dir {
                dialog = dialog.set_directory(directory);
            }
            if let Some(directory) = dialog.pick_folder() {
                self.set_backup_dir(Some(directory.to_string_lossy().into_owned()));
            }
        } else if panel.clear_backup_dir {
            self.set_backup_dir(None);
        }

        if let Some(text) = actions.quick_capture.submit_text {
            self.submit_quick_capture(ctx, text);
        } else if actions.quick_capture.cancel {
            self.show_quick_capture = false;
            self.quick_capture_just_opened = false;
            needs_reconcile = true;
        }

        for rel in actions.removed_images {
            delete_image_if_unreferenced(&self.data_dir, &rel, &self.data.notes);
            self.loaded_textures.remove(&rel);
        }

        if let Some(theme) = panel.add_custom_theme {
            let name = theme.name.clone();
            self.data.themes.push(theme);
            let _ = self.storage.flush_now(&self.data);
            self.set_status(format!("Tema '{name}' disimpan."));
        }
        if let Some(theme_id) = panel.delete_custom_theme {
            let fallback_id = if self.data.settings.default_theme_id == theme_id {
                self.data.settings.default_theme_id = String::from("yellow");
                String::from("yellow")
            } else {
                self.data.settings.default_theme_id.clone()
            };
            self.data.themes.retain(|t| t.id != theme_id);
            for note in &mut self.data.notes {
                if note.theme_id == theme_id {
                    note.theme_id = fallback_id.clone();
                    note.touch();
                }
            }
            let _ = self.storage.flush_now(&self.data);
            self.set_status("Tema kustom dihapus.");
        }

        if actions.toggle_word_count {
            self.data.settings.show_word_count = !self.data.settings.show_word_count;
            self.data.settings.updated_at = now_iso8601();
            self.storage.mark_dirty();
        }
        if panel.close_panel {
            self.show_main_panel = false;
            self.confirm_delete_id = None;
            self.confirm_empty_trash = false;
            needs_reconcile = true;
        }
        if actions.open_theme_creator {
            self.custom_theme_draft.open = true;
            self.open_main_panel(ctx);
        } else if actions.open_main_panel {
            self.open_main_panel(ctx);
        }
        if let Some(template) = panel.new_note_template {
            self.spawn_new_note_from_template(ctx, template);
        }

        if let Some(id) = panel.open_and_focus_note {
            if let Some(note) = self
                .data
                .notes
                .iter_mut()
                .find(|n| n.id == id && !n.is_trashed())
            {
                if note.is_archived {
                    note.unarchive();
                }
                note.is_visible = true;
                note.touch();
            }
            self.focus_note_id = Some(id);
            self.pending_tool_window_sync = 3;
            let _ = self.storage.flush_now(&self.data);
            needs_reconcile = true;
        }

        if let Some(id) = panel.toggle_note_visibility {
            self.toggle_note_visibility_by_id(ctx, &id);
        }

        if let Some(id) = panel.toggle_click_through
            && self.toggle_click_through_by_id(&id)
        {
            needs_reconcile = true;
        }

        for id in actions.hide_note_ids {
            self.hide_note_by_id(&id);
            needs_reconcile = true;
        }

        for id in actions.archive_note_ids {
            self.archive_note_by_id(&id);
            needs_reconcile = true;
        }

        if let Some(id) = panel.unarchive_note {
            self.unarchive_note_by_id(&id, false);
        }

        if panel.undo_trash {
            self.undo_trash();
            needs_reconcile = true;
        }
        if let Some(id) = panel.soft_delete_note {
            self.soft_delete_note_by_id(&id);
            if !self.show_main_panel {
                self.open_main_panel(ctx);
            }
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            needs_reconcile = true;
        }

        if let Some(id) = panel.restore_note {
            self.restore_note_by_id(&id);
            needs_reconcile = true;
        }

        if let Some(id) = panel.delete_note_forever {
            self.delete_note_forever_by_id(&id);
            needs_reconcile = true;
        }

        if panel.empty_trash {
            self.empty_trash();
        }

        if panel.export_json {
            self.handle_export_json();
        }
        if panel.export_markdown {
            self.handle_export_markdown();
        }
        if panel.import_json {
            self.handle_import_json(ctx);
        }

        if needs_reconcile {
            self.reconcile_root_mode(ctx);
        }
    }

    fn handle_export_json(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON Backup", &["json"])
            .set_file_name("tempelin-backup.json")
            .save_file()
        {
            match export_store_json(&self.data, &path) {
                Ok(()) => self.set_status("Backup JSON berhasil diekspor."),
                Err(err) => self.set_status(format!("Gagal ekspor JSON: {err}")),
            }
        }
    }

    fn handle_export_markdown(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Markdown", &["md"])
            .set_file_name("tempelin-notes.md")
            .save_file()
        {
            match export_notes_markdown(&self.data.notes, &path) {
                Ok(()) => self.set_status("Catatan aktif berhasil diekspor ke .md."),
                Err(err) => self.set_status(format!("Gagal ekspor Markdown: {err}")),
            }
        }
    }

    fn handle_import_json(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON Backup", &["json"])
            .pick_file()
        {
            match import_store_json(&path) {
                Ok(imported) => {
                    for incoming in &imported.notes {
                        if self.data.notes.iter().any(|note| {
                            note.id == incoming.id && note.updated_at < incoming.updated_at
                        }) {
                            self.editor_states.remove(&incoming.id);
                            self.clear_trash_undo_for(&incoming.id);
                        }
                    }
                    let count = merge_imported_data(&mut self.data, imported);
                    let _ = self.storage.flush_now(&self.data);
                    self.pending_tool_window_sync = 3;
                    self.reconcile_root_mode(ctx);
                    self.set_status(format!(
                        "Impor selesai: {count} catatan ditambahkan/diperbarui."
                    ));
                }
                Err(err) => self.set_status(err),
            }
        }
    }

    fn set_backup_dir(&mut self, directory: Option<String>) {
        if directory != self.data.settings.backup_dir {
            self.data.settings.backup_dir = directory;
            self.data.settings.updated_at = now_iso8601();
            self.storage.mark_dirty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_viewport_actions_keep_order_and_only_one_trash_target() {
        let mut actions = FrameActions::default();
        actions.record_panel(MainPanelActions {
            archive_note: Some("panel-archive".into()),
            soft_delete_note: Some("panel-trash".into()),
            ..Default::default()
        });
        actions.record_note(
            "child-a",
            ViewportPassOutcome {
                archive_requested: true,
                toggle_word_count: true,
                ..Default::default()
            },
        );
        actions.record_note(
            "child-b",
            ViewportPassOutcome {
                close_requested: true,
                hide_requested: true,
                soft_delete_requested: true,
                ..Default::default()
            },
        );
        assert_eq!(actions.archive_note_ids, ["panel-archive", "child-a"]);
        assert_eq!(actions.hide_note_ids, ["child-b"]);
        assert_eq!(
            actions.panel.soft_delete_note.as_deref(),
            Some("panel-trash")
        );
        assert!(actions.toggle_word_count);
    }
}
