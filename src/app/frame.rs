//! Render the root, optional Quick Capture and remaining notes in stable order.

use eframe::egui;
use std::collections::HashSet;
use std::sync::atomic::Ordering;

use super::actions::FrameActions;
use super::note_view::ensure_note_textures_loaded;
use super::windows::{quick_capture_viewport_title, viewport_title_for_note};
use super::{RootMode, TempelinApp};
use crate::ui::main_panel::render_main_panel;
use crate::ui::note_window::{COLLAPSED_HEIGHT, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};
use crate::ui::quick_capture::{QUICK_CAPTURE_HEIGHT, QUICK_CAPTURE_WIDTH, render_quick_capture};
use crate::win32;

#[derive(Debug, Clone, Copy)]
pub(super) struct ChildSpawnConfig {
    pos_x: f32,
    pos_y: f32,
    width: f32,
    height: f32,
    min_height: f32,
    is_pinned: bool,
}

impl TempelinApp {
    pub(super) fn render_viewports(&mut self, ctx: &egui::Context) -> FrameActions {
        let mut actions = FrameActions::default();
        let root = self.root_mode.clone();
        self.render_root(ctx, &root, &mut actions);
        if self.show_quick_capture && root != RootMode::QuickCapture {
            self.render_quick_capture_child(ctx, &mut actions);
        }
        let root_note_id = match &root {
            RootMode::Note(id) => Some(id.as_str()),
            _ => None,
        };
        self.render_child_notes(ctx, root_note_id, &mut actions);
        // Lazy texture eviction: keep GPU memory strictly for currently visible active notes.
        let visible_img_paths: HashSet<String> = self
            .data
            .notes
            .iter()
            .filter(|n| n.is_visible && n.is_active())
            .flat_map(|n| n.images.iter().cloned())
            .collect();
        self.loaded_textures
            .retain(|path, _| visible_img_paths.contains(path));
        actions
    }

    fn render_root(&mut self, ctx: &egui::Context, root: &RootMode, actions: &mut FrameActions) {
        let skip_root_geom = self.skip_root_geometry_sync_frames > 0;
        if self.skip_root_geometry_sync_frames > 0 {
            self.skip_root_geometry_sync_frames -= 1;
        }
        match root {
            RootMode::MainPanel => {
                let close = ctx.input(|i| i.viewport().close_requested()) && !self.should_exit;
                if close {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                if !skip_root_geom {
                    self.sync_main_panel_geometry(ctx);
                }

                let status_str = self.status_message.as_ref().map(|(s, _)| s.as_str());
                let backup_error = self.storage.backup_error();
                let mut panel_actions = render_main_panel(
                    ctx,
                    &self.data.notes,
                    &self.data.themes,
                    &mut self.main_panel_search,
                    &mut self.selected_tag,
                    &mut self.main_panel_tab,
                    &mut self.main_panel_selected_idx,
                    &mut self.main_panel_just_opened,
                    &mut self.custom_theme_draft,
                    &mut self.confirm_delete_id,
                    &mut self.confirm_empty_trash,
                    status_str,
                    self.data.settings.backup_dir.as_deref(),
                    backup_error.as_deref(),
                    &self.clipboard,
                    self.trash_undo.is_some(),
                );
                panel_actions.close_panel |= close;
                actions.record_panel(panel_actions);
            }
            RootMode::QuickCapture => self.render_capture(ctx, actions),
            RootMode::Note(active_root_id) => {
                if let Some(root_idx) = self.data.notes.iter().position(|n| &n.id == active_root_id)
                {
                    let root_pinned = self.data.notes[root_idx].is_pinned;
                    self.sync_root_always_on_top(ctx, root_pinned);

                    let root_hwnd = self.root_hwnd.load(Ordering::Relaxed);
                    if self.focus_note_id.as_deref() == Some(active_root_id.as_str()) {
                        if root_hwnd != 0 {
                            win32::show_window(root_hwnd, true);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        self.focus_note_id = None;
                    }

                    ensure_note_textures_loaded(
                        ctx,
                        &self.data.notes[root_idx],
                        &self.data_dir,
                        &mut self.loaded_textures,
                        &mut self.missing_images,
                    );

                    let outcome = self.render_note_viewport(
                        ctx,
                        root_idx,
                        (root_hwnd != 0).then_some(root_hwnd),
                        skip_root_geom,
                    );
                    if outcome.close_requested && !self.should_exit {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                    actions.record_note(active_root_id, outcome);
                }
            }
            RootMode::Hidden => {
                if ctx.input(|i| i.viewport().close_requested()) && !self.should_exit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            }
        }
    }

    fn render_capture(&mut self, ctx: &egui::Context, actions: &mut FrameActions) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            actions.quick_capture.cancel = true;
        }
        let qc_actions = render_quick_capture(
            ctx,
            &mut self.quick_capture_draft,
            &mut self.quick_capture_just_opened,
        );
        if let Some(text) = qc_actions.submit_text {
            actions.quick_capture.submit_text = Some(text);
        }
        actions.quick_capture.cancel |= qc_actions.cancel;
    }

    fn render_quick_capture_child(&mut self, ctx: &egui::Context, actions: &mut FrameActions) {
        let (cx, cy) = win32::compute_primary_center(
            QUICK_CAPTURE_WIDTH,
            QUICK_CAPTURE_HEIGHT,
            &self.last_monitors,
            ctx.pixels_per_point(),
        );
        let qc_builder = egui::ViewportBuilder::default()
            .with_title(quick_capture_viewport_title())
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_position([cx, cy])
            .with_inner_size([QUICK_CAPTURE_WIDTH, QUICK_CAPTURE_HEIGHT]);
        let qc_vp = egui::ViewportId::from_hash_of("tempelin_quick_capture");
        ctx.show_viewport_immediate(qc_vp, qc_builder, |qc_ctx, _class| {
            self.render_capture(qc_ctx, actions);
        });
    }

    fn render_child_notes(
        &mut self,
        ctx: &egui::Context,
        root_note_id: Option<&str>,
        actions: &mut FrameActions,
    ) {
        // The frame only queues structural changes, so note indices stay stable
        // throughout the synchronous viewport callbacks.
        for index in 0..self.data.notes.len() {
            let child_note = &self.data.notes[index];
            if !child_note.is_visible
                || !child_note.is_active()
                || root_note_id == Some(child_note.id.as_str())
            {
                continue;
            }

            ensure_note_textures_loaded(
                ctx,
                child_note,
                &self.data_dir,
                &mut self.loaded_textures,
                &mut self.missing_images,
            );

            let spawn = *self
                .child_spawn_configs
                .entry(child_note.id.clone())
                .or_insert_with(|| ChildSpawnConfig {
                    pos_x: child_note.pos_x,
                    pos_y: child_note.pos_y,
                    width: child_note.width.max(MIN_NOTE_WIDTH),
                    height: if child_note.is_collapsed {
                        COLLAPSED_HEIGHT
                    } else {
                        child_note.height.max(MIN_NOTE_HEIGHT)
                    },
                    min_height: if child_note.is_collapsed {
                        COLLAPSED_HEIGHT
                    } else {
                        MIN_NOTE_HEIGHT
                    },
                    is_pinned: child_note.is_pinned,
                });

            let mut builder = egui::ViewportBuilder::default()
                .with_title(viewport_title_for_note(&child_note.id))
                .with_decorations(false)
                .with_taskbar(false)
                .with_resizable(true)
                .with_min_inner_size([MIN_NOTE_WIDTH, spawn.min_height])
                .with_inner_size([spawn.width, spawn.height]);

            if spawn.pos_x.is_finite() && spawn.pos_y.is_finite() {
                builder = builder.with_position([spawn.pos_x, spawn.pos_y]);
            }
            if spawn.is_pinned {
                builder = builder.with_always_on_top();
            }

            let vp_id = egui::ViewportId::from_hash_of(&child_note.id);
            let should_focus = self.focus_note_id.as_deref() == Some(child_note.id.as_str());
            let outcome = ctx.show_viewport_immediate(vp_id, builder, |child_ctx, _class| {
                if should_focus {
                    if let Some(&h) = self.child_hwnds.get(&self.data.notes[index].id) {
                        win32::show_window(h, true);
                    }
                    child_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                let outcome = self.render_note_viewport(child_ctx, index, None, false);
                if outcome.close_requested {
                    child_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                outcome
            });
            if should_focus {
                self.focus_note_id = None;
            }
            actions.record_note(&self.data.notes[index].id, outcome);
        }
    }
}
