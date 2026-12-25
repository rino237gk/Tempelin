//! Native window lifecycle, root transitions, monitor geometry and Win32 styles.

use eframe::egui;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use super::{RootMode, TempelinApp};
use crate::models::Note;
use crate::storage::Storage;
use crate::ui::main_panel::{
    MAIN_PANEL_DEFAULT_HEIGHT, MAIN_PANEL_DEFAULT_WIDTH, MAIN_PANEL_MIN_HEIGHT,
    MAIN_PANEL_MIN_WIDTH,
};
use crate::ui::note_window::{COLLAPSED_HEIGHT, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};
use crate::ui::quick_capture::{QUICK_CAPTURE_HEIGHT, QUICK_CAPTURE_WIDTH};
use crate::win32::{self, EDGE_SNAP_THRESHOLD_PX};

pub fn viewport_title_for_note(note_id: &str) -> String {
    format!("Tempelin::{note_id}")
}

fn main_panel_viewport_title() -> &'static str {
    "Tempelin::MainPanel"
}

pub(super) fn quick_capture_viewport_title() -> &'static str {
    "Tempelin::QuickCapture"
}

impl TempelinApp {
    fn desired_root_mode(&self) -> RootMode {
        if self.show_main_panel {
            RootMode::MainPanel
        } else if self.show_quick_capture {
            RootMode::QuickCapture
        } else if let Some(first_vis) = self
            .data
            .notes
            .iter()
            .find(|n| n.is_visible && n.is_active())
        {
            RootMode::Note(first_vis.id.clone())
        } else {
            RootMode::Hidden
        }
    }

    pub(super) fn root_note_id(&self) -> Option<&str> {
        match &self.root_mode {
            RootMode::Note(id) => Some(id.as_str()),
            _ => None,
        }
    }

    pub(super) fn reconcile_root_mode(&mut self, ctx: &egui::Context) {
        let target = self.desired_root_mode();
        if target == self.root_mode {
            return;
        }

        if let RootMode::Note(old_id) = &self.root_mode {
            self.last_viewport_rects.remove(old_id);
            self.applied_opacities.remove(old_id);
            self.applied_click_through.remove(old_id);
        }

        self.root_mode = target.clone();
        self.skip_root_geometry_sync_frames = 2;

        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        match target {
            RootMode::Hidden => {
                self.child_spawn_configs.clear();
                self.last_viewport_rects.clear();
                self.child_hwnds.clear();
                self.applied_opacities.clear();
                self.applied_click_through.clear();
                if hwnd != 0 {
                    win32::set_click_through(hwnd, false);
                    win32::show_window(hwnd, false);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            RootMode::MainPanel => {
                if hwnd != 0 {
                    win32::set_click_through(hwnd, false);
                    win32::show_window(hwnd, true);
                    win32::set_always_on_top(hwnd, false);
                    win32::set_window_opacity(hwnd, 1.0);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::Normal,
                ));
                self.applied_root_pinned = Some(false);

                let (pos_x, pos_y, width, height) = self.main_panel_rect.unwrap_or((
                    140.0,
                    120.0,
                    MAIN_PANEL_DEFAULT_WIDTH,
                    MAIN_PANEL_DEFAULT_HEIGHT,
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    pos_x, pos_y,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    MAIN_PANEL_MIN_WIDTH,
                    MAIN_PANEL_MIN_HEIGHT,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    width.max(MAIN_PANEL_MIN_WIDTH),
                    height.max(MAIN_PANEL_MIN_HEIGHT),
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                    main_panel_viewport_title().to_owned(),
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.pending_tool_window_sync = 3;
            }
            RootMode::QuickCapture => {
                if hwnd != 0 {
                    win32::set_click_through(hwnd, false);
                    win32::show_window(hwnd, true);
                    win32::set_always_on_top(hwnd, true);
                    win32::set_window_opacity(hwnd, 1.0);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::AlwaysOnTop,
                ));
                self.applied_root_pinned = Some(true);

                let (cx, cy) = win32::compute_primary_center(
                    QUICK_CAPTURE_WIDTH,
                    QUICK_CAPTURE_HEIGHT,
                    &self.last_monitors,
                    ctx.pixels_per_point(),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(cx, cy)));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
                    320.0,
                    QUICK_CAPTURE_HEIGHT,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    QUICK_CAPTURE_WIDTH,
                    QUICK_CAPTURE_HEIGHT,
                )));
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                    quick_capture_viewport_title().to_owned(),
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.pending_tool_window_sync = 3;
            }
            RootMode::Note(note_id) => {
                self.child_spawn_configs.remove(&note_id);
                self.child_hwnds.remove(&note_id);
                self.last_viewport_rects.remove(&note_id);
                self.applied_opacities.remove(&note_id);
                self.applied_click_through.remove(&note_id);

                if let Some(note) = self.data.notes.iter().find(|n| n.id == note_id) {
                    if hwnd != 0 {
                        win32::show_window(hwnd, true);
                        win32::set_always_on_top(hwnd, note.is_pinned);
                        sync_note_click_through(
                            &note.id,
                            hwnd,
                            note.is_click_through,
                            &mut self.applied_click_through,
                        );
                        sync_note_opacity(
                            &note.id,
                            hwnd,
                            note.effective_opacity(),
                            &mut self.applied_opacities,
                        );
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    apply_note_to_root_viewport(ctx, note);
                    self.applied_root_pinned = Some(note.is_pinned);
                }
                self.pending_tool_window_sync = 3;
            }
        }
    }

    pub(super) fn ensure_hwnd_and_style(&mut self, frame: &eframe::Frame) {
        if self.root_hwnd.load(Ordering::Relaxed) == 0
            && let Some(hwnd) = win32::extract_hwnd(frame)
        {
            self.root_hwnd.store(hwnd, Ordering::Relaxed);
        }

        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 && !self.win_style_applied {
            win32::apply_tool_window_style(hwnd);
            if let Some(root_id) = self.root_note_id().map(str::to_owned)
                && let Some(note) = self.data.notes.iter().find(|n| n.id == root_id)
            {
                win32::set_always_on_top(hwnd, note.is_pinned);
                sync_note_click_through(
                    &note.id,
                    hwnd,
                    note.is_click_through,
                    &mut self.applied_click_through,
                );
                sync_note_opacity(
                    &note.id,
                    hwnd,
                    note.effective_opacity(),
                    &mut self.applied_opacities,
                );
                self.applied_root_pinned = Some(note.is_pinned);
            }
            self.win_style_applied = true;
        }

        if self.pending_tool_window_sync > 0 {
            win32::apply_tool_window_style_to_all_app_windows();

            let root_id = self.root_note_id().map(str::to_owned);
            if hwnd != 0 {
                match &root_id {
                    Some(id) => {
                        if let Some(note) = self.data.notes.iter().find(|n| &n.id == id) {
                            sync_note_click_through(
                                &note.id,
                                hwnd,
                                note.is_click_through,
                                &mut self.applied_click_through,
                            );
                            sync_note_opacity(
                                &note.id,
                                hwnd,
                                note.effective_opacity(),
                                &mut self.applied_opacities,
                            );
                        }
                    }
                    None if self.root_mode == RootMode::MainPanel
                        || self.root_mode == RootMode::QuickCapture =>
                    {
                        win32::set_click_through(hwnd, false);
                        win32::set_window_opacity(hwnd, 1.0);
                    }
                    None => {}
                }
            }

            for child_note in &self.data.notes {
                if !child_note.is_visible
                    || !child_note.is_active()
                    || root_id.as_deref() == Some(child_note.id.as_str())
                {
                    continue;
                }
                let child_hwnd = self.child_hwnds.get(&child_note.id).copied().or_else(|| {
                    let found =
                        win32::find_window_by_title(&viewport_title_for_note(&child_note.id));
                    if let Some(h) = found {
                        self.child_hwnds.insert(child_note.id.clone(), h);
                    }
                    found
                });
                if let Some(h) = child_hwnd {
                    sync_note_click_through(
                        &child_note.id,
                        h,
                        child_note.is_click_through,
                        &mut self.applied_click_through,
                    );
                    sync_note_opacity(
                        &child_note.id,
                        h,
                        child_note.effective_opacity(),
                        &mut self.applied_opacities,
                    );
                }
            }

            self.pending_tool_window_sync -= 1;
        }
    }

    pub(super) fn sync_root_always_on_top(&mut self, ctx: &egui::Context, pinned: bool) {
        if self.applied_root_pinned == Some(pinned) {
            return;
        }
        let level = if pinned {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));

        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            win32::set_always_on_top(hwnd, pinned);
        }
        self.applied_root_pinned = Some(pinned);
    }

    pub(super) fn open_main_panel(&mut self, ctx: &egui::Context) {
        self.show_main_panel = true;
        self.main_panel_just_opened = true;
        self.reconcile_root_mode(ctx);
        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            win32::show_window(hwnd, true);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub(super) fn toggle_main_panel(&mut self, ctx: &egui::Context) {
        if self.show_main_panel {
            self.show_main_panel = false;
            self.confirm_delete_id = None;
            self.confirm_empty_trash = false;
            self.reconcile_root_mode(ctx);
        } else {
            self.open_main_panel(ctx);
        }
    }

    pub(super) fn open_quick_capture(&mut self, ctx: &egui::Context) {
        self.last_monitors = win32::enumerate_monitor_work_areas();
        self.show_quick_capture = true;
        self.quick_capture_just_opened = true;
        self.quick_capture_draft.clear();
        self.pending_tool_window_sync = 3;
        self.reconcile_root_mode(ctx);
        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 && self.root_mode == RootMode::QuickCapture {
            win32::show_window(hwnd, true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    pub(super) fn rescue_offscreen_notes(&mut self, ctx: &egui::Context) {
        let monitors = win32::enumerate_monitor_work_areas();
        if monitors.is_empty() {
            return;
        }
        let layout_changed = monitors != self.last_monitors;
        self.last_monitors = monitors;
        if !layout_changed {
            return;
        }

        let ppp = ctx.pixels_per_point().max(0.5);
        let root_id = self.root_note_id().map(str::to_owned);
        let mut any_rescued = false;
        let mut reset_ids = Vec::new();
        let mut rescued_root_pos: Option<(f32, f32)> = None;

        for note in &mut self.data.notes {
            let note_h = if note.is_collapsed {
                COLLAPSED_HEIGHT
            } else {
                note.height.max(MIN_NOTE_HEIGHT)
            };
            let (nx, ny) = win32::ensure_position_on_monitors(
                note.pos_x,
                note.pos_y,
                note.width.max(MIN_NOTE_WIDTH),
                note_h,
                &self.last_monitors,
                ppp,
            );
            if (nx - note.pos_x).abs() > 0.5 || (ny - note.pos_y).abs() > 0.5 {
                note.pos_x = nx;
                note.pos_y = ny;
                note.touch();
                reset_ids.push(note.id.clone());
                if root_id.as_deref() == Some(note.id.as_str()) {
                    rescued_root_pos = Some((nx, ny));
                }
                any_rescued = true;
            }
        }

        for id in reset_ids {
            self.child_spawn_configs.remove(&id);
            self.last_viewport_rects.remove(&id);
        }
        if let Some((rx, ry)) = rescued_root_pos {
            self.skip_root_geometry_sync_frames = 2;
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(rx, ry)));
        }
        if any_rescued {
            self.storage.mark_dirty();
        }
    }

    pub(super) fn clear_runtime_note_caches(&mut self, note_id: &str) {
        self.child_spawn_configs.remove(note_id);
        self.child_hwnds.remove(note_id);
        self.applied_opacities.remove(note_id);
        self.applied_click_through.remove(note_id);
        self.last_viewport_rects.remove(note_id);
    }

    pub(super) fn sync_main_panel_geometry(&mut self, ctx: &egui::Context) {
        if self.skip_root_geometry_sync_frames > 0 {
            return;
        }
        let (outer_rect, inner_rect) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.outer_rect, vp.inner_rect)
        });
        if let (Some(outer), Some(inner)) = (outer_rect, inner_rect) {
            self.main_panel_rect = Some((
                outer.min.x,
                outer.min.y,
                inner.width().max(MAIN_PANEL_MIN_WIDTH),
                inner.height().max(MAIN_PANEL_MIN_HEIGHT),
            ));
        }
    }
}

pub(super) fn resolve_note_hwnd(
    note_id: &str,
    root_hwnd: Option<isize>,
    child_hwnds: &mut HashMap<String, isize>,
) -> Option<isize> {
    root_hwnd.or_else(|| {
        child_hwnds.get(note_id).copied().or_else(|| {
            let found = win32::find_window_by_title(&viewport_title_for_note(note_id));
            if let Some(h) = found {
                child_hwnds.insert(note_id.to_owned(), h);
            }
            found
        })
    })
}

pub(super) fn sync_note_opacity(
    note_id: &str,
    hwnd: isize,
    opacity: f32,
    applied_opacities: &mut HashMap<String, u8>,
) {
    let alpha = win32::opacity_to_alpha_byte(opacity);
    if applied_opacities.get(note_id).copied() == Some(alpha) {
        return;
    }
    win32::set_window_opacity(hwnd, opacity);
    applied_opacities.insert(note_id.to_owned(), alpha);
}

pub(super) fn sync_note_click_through(
    note_id: &str,
    hwnd: isize,
    enabled: bool,
    applied_click_through: &mut HashMap<String, bool>,
) {
    if applied_click_through.get(note_id).copied() == Some(enabled) {
        return;
    }
    win32::set_click_through(hwnd, enabled);
    applied_click_through.insert(note_id.to_owned(), enabled);
}

pub(super) fn sync_viewport_geometry(
    vp_ctx: &egui::Context,
    note: &mut Note,
    hwnd: Option<isize>,
    last_viewport_rects: &mut HashMap<String, (f32, f32, f32, f32)>,
    storage: &mut Storage,
) {
    let (outer_rect, inner_rect) = vp_ctx.input(|i| {
        let vp = i.viewport();
        (vp.outer_rect, vp.inner_rect)
    });

    let (Some(outer), Some(inner)) = (outer_rect, inner_rect) else {
        return;
    };

    let mut current = (outer.min.x, outer.min.y, inner.width(), inner.height());
    let prev = last_viewport_rects.get(&note.id).copied();
    let moved =
        prev.is_some_and(|p| (p.0 - current.0).abs() > 0.5 || (p.1 - current.1).abs() > 0.5);
    let resized =
        prev.is_some_and(|p| (p.2 - current.2).abs() > 0.5 || (p.3 - current.3).abs() > 0.5);

    if moved
        && let Some(h) = hwnd
        && let Some(work) = win32::get_monitor_work_area(h)
    {
        let ppp = vp_ctx.pixels_per_point().max(0.5);
        let snapped = win32::snap_position_to_work_area(
            current.0,
            current.1,
            outer.width(),
            outer.height(),
            work.left as f32 / ppp,
            work.top as f32 / ppp,
            work.right as f32 / ppp,
            work.bottom as f32 / ppp,
            EDGE_SNAP_THRESHOLD_PX,
        );
        if (snapped.0 - current.0).abs() > 0.5 || (snapped.1 - current.1).abs() > 0.5 {
            vp_ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                snapped.0, snapped.1,
            )));
            current.0 = snapped.0;
            current.1 = snapped.1;
        }
    }

    last_viewport_rects.insert(note.id.clone(), current);

    if moved || resized {
        note.pos_x = current.0;
        note.pos_y = current.1;
        note.width = current.2.max(MIN_NOTE_WIDTH);
        if !note.is_collapsed {
            note.height = current.3.max(MIN_NOTE_HEIGHT);
        }
        note.touch();
        storage.mark_dirty();
    }
}

fn apply_note_to_root_viewport(ctx: &egui::Context, note: &Note) {
    let min_h = if note.is_collapsed {
        COLLAPSED_HEIGHT
    } else {
        MIN_NOTE_HEIGHT
    };
    let target_h = if note.is_collapsed {
        COLLAPSED_HEIGHT
    } else {
        note.height.max(MIN_NOTE_HEIGHT)
    };

    if note.pos_x.is_finite() && note.pos_y.is_finite() {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            note.pos_x, note.pos_y,
        )));
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
        MIN_NOTE_WIDTH,
        min_h,
    )));
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
        note.width.max(MIN_NOTE_WIDTH),
        target_h,
    )));
    let level = if note.is_pinned {
        egui::WindowLevel::AlwaysOnTop
    } else {
        egui::WindowLevel::Normal
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    ctx.send_viewport_cmd(egui::ViewportCommand::Title(viewport_title_for_note(
        &note.id,
    )));
}
