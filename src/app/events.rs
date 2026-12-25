//! Dispatch external commands in arrival order within each source.

use eframe::egui;

use super::{RootMode, TempelinApp};
use crate::hotkey::HotkeyCommand;
use crate::models::now_iso8601;
use crate::reminder::TriggeredReminder;
use crate::tray::TrayCommand;
use crate::ui::main_panel::MainPanelTab;
use crate::win32;

impl TempelinApp {
    fn toggle_autostart(&mut self) {
        let target = !self.data.settings.autostart;
        match win32::set_autostart(target) {
            Ok(()) => {
                self.data.settings.autostart = target;
                self.data.settings.updated_at = now_iso8601();
                if let Some(tray) = &self.tray {
                    tray.set_autostart_checked(target);
                }
                let _ = self.storage.flush_now(&self.data);
            }
            Err(_) => {
                if let Some(tray) = &self.tray {
                    tray.set_autostart_checked(self.data.settings.autostart);
                }
            }
        }
    }

    pub(super) fn handle_external_commands(&mut self, ctx: &egui::Context) {
        let tray_cmds: Vec<TrayCommand> = self
            .tray
            .as_ref()
            .map(|tray| std::iter::from_fn(|| tray.try_recv()).collect())
            .unwrap_or_default();

        for cmd in tray_cmds {
            match cmd {
                TrayCommand::ToggleMainPanel => self.toggle_main_panel(ctx),
                TrayCommand::OpenMainPanel => self.open_main_panel(ctx),
                TrayCommand::OpenQuickCapture => self.open_quick_capture(ctx),
                TrayCommand::ToggleNoteFromTray(note_id) => {
                    self.toggle_note_visibility_by_id(ctx, &note_id);
                }
                TrayCommand::NewNote => self.spawn_new_note(ctx),
                TrayCommand::ToggleShowHideAll => self.toggle_show_hide_all(ctx),
                TrayCommand::ToggleAutostart => self.toggle_autostart(),
                TrayCommand::Exit => {
                    self.should_exit = true;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                    return;
                }
            }
        }

        let hotkey_cmds: Vec<HotkeyCommand> = self
            .hotkey
            .as_ref()
            .map(|hk| std::iter::from_fn(|| hk.try_recv()).collect())
            .unwrap_or_default();

        for cmd in hotkey_cmds {
            match cmd {
                HotkeyCommand::NewNote => self.spawn_new_note(ctx),
                HotkeyCommand::ToggleShowHideAll => self.toggle_show_hide_all(ctx),
                HotkeyCommand::QuickCapture => self.open_quick_capture(ctx),
            }
        }

        let mut context_latest: Option<Option<String>> = None;
        while let Some(proc_opt) = self.context_watcher.try_recv() {
            context_latest = Some(proc_opt);
        }
        if let Some(active_app) = context_latest {
            let mut changed = false;
            let mut hidden_ids = Vec::new();
            for note in &mut self.data.notes {
                if !note.is_active() {
                    continue;
                }
                if let Some(target_proc) = &note.pinned_process {
                    let should_show = active_app.as_deref() == Some(target_proc.as_str());
                    if note.is_visible != should_show {
                        note.is_visible = should_show;
                        if !should_show {
                            hidden_ids.push(note.id.clone());
                        }
                        changed = true;
                    }
                }
            }
            if changed {
                for id in hidden_ids {
                    self.clear_runtime_note_caches(&id);
                }
                self.pending_tool_window_sync = 3;
                self.reconcile_root_mode(ctx);
                self.storage.mark_dirty();
            }
        }

        let due_reminders: Vec<TriggeredReminder> =
            std::iter::from_fn(|| self.reminder.try_recv()).collect();
        for rem in due_reminders {
            if let Some(note) = self
                .data
                .notes
                .iter_mut()
                .find(|n| n.id == rem.note_id && !n.is_trashed())
            {
                note.reminder_at = None;
                note.is_archived = false;
                note.is_collapsed = false;
                note.is_visible = true;
                note.touch();
                self.focus_note_id = Some(rem.note_id.clone());
                self.pending_tool_window_sync = 3;
                self.reconcile_root_mode(ctx);
                let _ = self.storage.flush_now(&self.data);
                self.set_status(format!("Pengingat: {}", rem.title));
            }
        }
    }

    pub(super) fn sync_background_services(&mut self) {
        self.clipboard.set_visible(
            self.root_mode == RootMode::MainPanel && self.main_panel_tab == MainPanelTab::Clipboard,
        );

        if let Some(tray) = &mut self.tray {
            tray.sync_quick_list(&self.data.notes);
        }
        self.reminder.sync_notes(&self.data.notes);
        self.context_watcher.set_enabled(
            self.data
                .notes
                .iter()
                .any(|n| n.is_active() && n.pinned_process.is_some()),
        );
    }
}
