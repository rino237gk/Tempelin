//! Note creation, visibility, archive, trash, and per-note cache cleanup.

use eframe::egui;
use std::sync::atomic::Ordering;
use std::time::Instant;

use super::TempelinApp;
use super::windows::{resolve_note_hwnd, sync_note_click_through, sync_note_opacity};
use crate::images::delete_image_if_unreferenced;
use crate::models::{Note, NoteTemplate, StoreData};

pub(super) struct TrashUndo {
    note_id: String,
    was_visible: bool,
    was_archived: bool,
    was_click_through: bool,
    pub(super) created_at: Instant,
}

impl TrashUndo {
    fn move_to_trash(notes: &mut [Note], note_id: &str) -> Option<Self> {
        let note = notes
            .iter_mut()
            .find(|n| n.id == note_id && !n.is_trashed())?;
        let undo = Self {
            note_id: note_id.to_owned(),
            was_visible: note.is_visible,
            was_archived: note.is_archived,
            was_click_through: note.is_click_through,
            created_at: Instant::now(),
        };
        note.move_to_trash();
        Some(undo)
    }

    fn undo(self, notes: &mut [Note]) -> bool {
        let Some(note) = notes
            .iter_mut()
            .find(|n| n.id == self.note_id && n.is_trashed())
        else {
            return false;
        };
        note.restore_from_trash();
        note.is_visible = self.was_visible;
        note.is_archived = self.was_archived;
        note.is_click_through = self.was_click_through;
        true
    }
}

/// Restore from the manager always shows the note. Undo restores its previous flags.
fn restore_note(notes: &mut [Note], note_id: &str) {
    if let Some(note) = notes.iter_mut().find(|n| n.id == note_id) {
        note.restore_from_trash();
        note.is_visible = true;
    }
}

/// Return the new visibility of active notes, creating a blank one if needed.
fn toggle_active_visibility(data: &mut StoreData) -> bool {
    let show = !data
        .notes
        .iter()
        .any(|note| note.is_active() && note.is_visible);
    if show && !data.notes.iter().any(Note::is_active) {
        data.notes
            .push(Note::new(data.settings.default_theme_id.clone(), 0));
    }
    for note in &mut data.notes {
        if note.is_active() {
            note.is_visible = show;
        }
    }
    show
}

impl TempelinApp {
    pub(super) fn spawn_new_note(&mut self, ctx: &egui::Context) {
        self.spawn_new_note_from_template(ctx, NoteTemplate::Blank);
    }

    pub(super) fn spawn_new_note_from_template(
        &mut self,
        ctx: &egui::Context,
        template: NoteTemplate,
    ) {
        let theme_id = self.data.settings.default_theme_id.clone();
        let active_count = self.data.notes.iter().filter(|n| n.is_active()).count();
        let note = Note::from_template(template, theme_id, active_count);
        self.show_new_note(ctx, note);
    }

    fn show_new_note(&mut self, ctx: &egui::Context, note: Note) {
        let note_id = note.id.clone();
        self.data.notes.push(note);
        self.focus_note_id = Some(note_id);
        self.pending_tool_window_sync = 3;
        self.reconcile_root_mode(ctx);
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn toggle_show_hide_all(&mut self, ctx: &egui::Context) {
        if toggle_active_visibility(&mut self.data) {
            self.pending_tool_window_sync = 3;
        } else {
            self.child_spawn_configs.clear();
            self.child_hwnds.clear();
            self.applied_opacities.clear();
            self.applied_click_through.clear();
            self.last_viewport_rects.clear();
        }
        self.reconcile_root_mode(ctx);
        self.storage.mark_dirty();
    }

    pub(super) fn submit_quick_capture(&mut self, ctx: &egui::Context, text: String) {
        self.show_quick_capture = false;
        self.quick_capture_just_opened = false;
        self.spawn_note_from_text(ctx, "Catatan Kilat", text);
    }

    pub(super) fn spawn_note_from_text(&mut self, ctx: &egui::Context, title: &str, text: String) {
        let theme_id = self.data.settings.default_theme_id.clone();
        let active_count = self.data.notes.iter().filter(|n| n.is_active()).count();
        let mut note = Note::new(theme_id, active_count);
        note.title = title.to_owned();
        note.content = text;
        note.is_visible = true;
        self.show_new_note(ctx, note);
    }

    pub(super) fn toggle_note_visibility_by_id(&mut self, ctx: &egui::Context, note_id: &str) {
        let became_visible = if let Some(note) = self
            .data
            .notes
            .iter_mut()
            .find(|n| n.id == note_id && n.is_active())
        {
            note.is_visible = !note.is_visible;
            note.touch();
            note.is_visible
        } else {
            return;
        };

        if became_visible {
            self.focus_note_id = Some(note_id.to_owned());
            self.pending_tool_window_sync = 3;
            let _ = self.storage.flush_now(&self.data);
        } else {
            self.clear_runtime_note_caches(note_id);
            let _ = self.storage.flush_now(&self.data);
        }
        self.reconcile_root_mode(ctx);
    }

    pub(super) fn toggle_click_through_by_id(&mut self, note_id: &str) -> bool {
        let Some(note) = self
            .data
            .notes
            .iter_mut()
            .find(|n| n.id == note_id && n.is_active())
        else {
            return false;
        };

        note.is_click_through = !note.is_click_through;
        if note.is_click_through && !note.is_visible {
            note.is_visible = true;
        }
        note.touch();
        let is_ghost = note.is_click_through;
        let eff_opacity = note.effective_opacity();

        let hwnd = if self.root_note_id() == Some(note_id) {
            let h = self.root_hwnd.load(Ordering::Relaxed);
            (h != 0).then_some(h)
        } else {
            resolve_note_hwnd(note_id, None, &mut self.child_hwnds)
        };

        if let Some(h) = hwnd {
            sync_note_click_through(note_id, h, is_ghost, &mut self.applied_click_through);
            sync_note_opacity(note_id, h, eff_opacity, &mut self.applied_opacities);
        }

        self.pending_tool_window_sync = 3;
        let _ = self.storage.flush_now(&self.data);
        true
    }

    pub(super) fn hide_note_by_id(&mut self, note_id: &str) {
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.is_visible = false;
            note.touch();
        }
        self.clear_runtime_note_caches(note_id);
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn archive_note_by_id(&mut self, note_id: &str) {
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.archive();
        }
        self.clear_runtime_note_caches(note_id);
        if self.focus_note_id.as_deref() == Some(note_id) {
            self.focus_note_id = None;
        }
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn unarchive_note_by_id(&mut self, note_id: &str, make_visible: bool) {
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.unarchive();
            if make_visible {
                note.is_visible = true;
            }
        }
        if make_visible {
            self.focus_note_id = Some(note_id.to_owned());
            self.pending_tool_window_sync = 3;
        }
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn soft_delete_note_by_id(&mut self, note_id: &str) {
        let Some(undo) = TrashUndo::move_to_trash(&mut self.data.notes, note_id) else {
            return;
        };
        self.trash_undo = Some(undo);
        self.clear_runtime_note_caches(note_id);
        if self.focus_note_id.as_deref() == Some(note_id) {
            self.focus_note_id = None;
        }
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn undo_trash(&mut self) {
        let Some(undo) = self.trash_undo.take() else {
            return;
        };
        if undo.undo(&mut self.data.notes) {
            self.pending_tool_window_sync = 3;
            let _ = self.storage.flush_now(&self.data);
        }
    }

    pub(super) fn restore_note_by_id(&mut self, note_id: &str) {
        self.clear_trash_undo_for(note_id);
        restore_note(&mut self.data.notes, note_id);
        self.focus_note_id = Some(note_id.to_owned());
        self.pending_tool_window_sync = 3;
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn delete_note_forever_by_id(&mut self, note_id: &str) {
        let Some(idx) = self.data.notes.iter().position(|n| n.id == note_id) else {
            return;
        };
        let removed_images = self.data.notes.remove(idx).images;
        for rel in removed_images {
            delete_image_if_unreferenced(&self.data_dir, &rel, &self.data.notes);
            self.loaded_textures.remove(&rel);
        }
        self.clear_all_note_state(note_id);
        let _ = self.storage.flush_now(&self.data);
    }

    pub(super) fn empty_trash(&mut self) {
        let mut trashed_ids = Vec::new();
        let mut candidate_images = Vec::new();
        for note in &self.data.notes {
            if note.is_trashed() {
                trashed_ids.push(note.id.clone());
                candidate_images.extend(note.images.iter().cloned());
            }
        }
        if trashed_ids.is_empty() {
            return;
        }
        self.data.notes.retain(|n| !n.is_trashed());
        for rel in candidate_images {
            delete_image_if_unreferenced(&self.data_dir, &rel, &self.data.notes);
            self.loaded_textures.remove(&rel);
        }
        for id in trashed_ids {
            self.clear_all_note_state(&id);
        }
        let _ = self.storage.flush_now(&self.data);
    }

    fn clear_all_note_state(&mut self, note_id: &str) {
        self.clear_trash_undo_for(note_id);
        self.clear_runtime_note_caches(note_id);
        self.theme_picker_open.remove(note_id);
        self.checklist_open.remove(note_id);
        self.checklist_drafts.remove(note_id);
        self.tag_editor_open.remove(note_id);
        self.tag_drafts.remove(note_id);
        self.reminder_editor_open.remove(note_id);
        self.reminder_drafts.remove(note_id);
        self.reminder_errors.remove(note_id);
        self.app_pin_editor_open.remove(note_id);
        self.app_pin_drafts.remove(note_id);
        self.copied_feedback.remove(note_id);
        self.editor_states.remove(note_id);
        if self.confirm_delete_id.as_deref() == Some(note_id) {
            self.confirm_delete_id = None;
        }
        if self.focus_note_id.as_deref() == Some(note_id) {
            self.focus_note_id = None;
        }
    }

    pub(super) fn clear_trash_undo_for(&mut self, note_id: &str) {
        if self
            .trash_undo
            .as_ref()
            .is_some_and(|undo| undo.note_id == note_id)
        {
            self.trash_undo = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manager_restore_shows_an_archived_note_and_invalidates_stale_undo()
    -> Result<(), &'static str> {
        let mut notes = [Note::from_template(NoteTemplate::DailyTodo, "green", 0)];
        let id = notes[0].id.clone();
        let tasks = notes[0].checklist.clone();
        notes[0].archive();
        let undo = TrashUndo::move_to_trash(&mut notes, &id).ok_or("archive to trash")?;
        assert!(notes[0].is_trashed());
        assert!(!notes[0].is_archived && !notes[0].is_visible);
        assert!(TrashUndo::move_to_trash(&mut notes, &id).is_none());

        restore_note(&mut notes, &id);
        assert!(!undo.undo(&mut notes));
        assert!(notes[0].is_active() && notes[0].is_visible);
        assert_eq!(notes[0].checklist, tasks);
        Ok(())
    }

    #[test]
    fn undo_restores_the_matching_notes_visibility_archive_and_ghost_flags()
    -> Result<(), &'static str> {
        for (visible, archived, ghost) in [
            (true, false, true),
            (false, false, false),
            (false, true, false),
        ] {
            let mut notes = [Note::new("yellow", 0), Note::new("blue", 1)];
            notes[0].move_to_trash();
            let other = notes[0].clone();
            let id = notes[1].id.clone();
            notes[1].is_visible = visible;
            notes[1].is_archived = archived;
            notes[1].is_click_through = ghost;

            let undo = TrashUndo::move_to_trash(&mut notes, &id).ok_or("move to trash")?;
            assert!(!notes[1].is_click_through);
            notes.swap(0, 1);
            assert!(undo.undo(&mut notes));
            let restored = &notes[0];
            assert_eq!(restored.id, id);
            assert!(!restored.is_trashed());
            assert_eq!(restored.is_visible, visible);
            assert_eq!(restored.is_archived, archived);
            assert_eq!(restored.is_click_through, ghost);
            assert_eq!(notes[1], other);
        }
        Ok(())
    }

    #[test]
    fn toggle_all_creates_only_one_active_note_and_preserves_archive_and_trash() {
        let mut data = StoreData::default_initial();
        data.settings.default_theme_id = "blue".into();
        data.notes[0].archive();
        let mut deleted = Note::new("pink", 1);
        deleted.move_to_trash();
        data.notes.push(deleted);
        let inactive = data.notes.clone();

        assert!(toggle_active_visibility(&mut data));
        assert_eq!(data.notes.len(), 3);
        assert_eq!(data.notes[2].theme_id, "blue");
        assert!(data.notes[2].is_visible);
        assert!(!toggle_active_visibility(&mut data));
        assert!(!data.notes[2].is_visible);
        assert!(toggle_active_visibility(&mut data));
        assert!(data.notes[2].is_visible);
        assert_eq!(data.notes.len(), 3);
        assert_eq!(data.notes[..2], inactive);
    }
}
