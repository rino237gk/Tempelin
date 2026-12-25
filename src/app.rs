//! Application state, initialization and the order of work in each eframe update.

mod actions;
mod events;
mod frame;
mod note_view;
mod notes;
mod windows;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::clipboard::ClipboardHistory;
use crate::context_watcher::ContextWatcher;
use crate::hotkey::HotkeyController;
use crate::images::data_dir_from_storage_path;
use crate::models::StoreData;
use crate::reminder::ReminderScheduler;
use crate::storage::{Storage, TRASH_RETENTION_DAYS, purge_expired_trash};
use crate::tray::TrayController;
use crate::ui::main_panel::{CustomThemeDraft, MainPanelTab};
use crate::ui::note_window::EditorFormatState;
use crate::ui::theme::{LoadedFontCaps, configure_fonts};
use crate::win32::{self, MonitorWorkArea};

use frame::ChildSpawnConfig;
use notes::TrashUndo;
pub use windows::viewport_title_for_note;
use windows::{sync_note_click_through, sync_note_opacity};

#[derive(Debug, Clone, PartialEq, Eq)]
enum RootMode {
    Hidden,
    MainPanel,
    QuickCapture,
    Note(String),
}

const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1800);
const STATUS_BANNER_DURATION: Duration = Duration::from_secs(4);
const TRASH_UNDO_DURATION: Duration = Duration::from_secs(6);

pub struct TempelinApp {
    data: StoreData,
    storage: Storage,
    data_dir: PathBuf,
    tray: Option<TrayController>,
    hotkey: Option<HotkeyController>,
    reminder: ReminderScheduler,
    context_watcher: ContextWatcher,
    clipboard: ClipboardHistory,
    root_hwnd: Arc<AtomicIsize>,
    win_style_applied: bool,
    applied_root_pinned: Option<bool>,
    show_main_panel: bool,
    main_panel_tab: MainPanelTab,
    main_panel_selected_idx: usize,
    main_panel_just_opened: bool,
    custom_theme_draft: CustomThemeDraft,
    show_quick_capture: bool,
    quick_capture_draft: String,
    quick_capture_just_opened: bool,
    root_mode: RootMode,
    should_exit: bool,
    pending_tool_window_sync: u8,
    skip_root_geometry_sync_frames: u8,
    main_panel_search: String,
    selected_tag: Option<String>,
    confirm_delete_id: Option<String>,
    confirm_empty_trash: bool,
    status_message: Option<(String, Instant)>,
    trash_undo: Option<TrashUndo>,
    main_panel_rect: Option<(f32, f32, f32, f32)>,
    focus_note_id: Option<String>,
    child_spawn_configs: HashMap<String, ChildSpawnConfig>,
    last_viewport_rects: HashMap<String, (f32, f32, f32, f32)>,
    theme_picker_open: HashSet<String>,
    // Store only explicit overrides. A saved list starts expanded by default.
    checklist_open: HashMap<String, bool>,
    checklist_drafts: HashMap<String, String>,
    tag_editor_open: HashSet<String>,
    tag_drafts: HashMap<String, String>,
    reminder_editor_open: HashSet<String>,
    reminder_drafts: HashMap<String, String>,
    reminder_errors: HashMap<String, Option<String>>,
    app_pin_editor_open: HashSet<String>,
    app_pin_drafts: HashMap<String, String>,
    copied_feedback: HashMap<String, Instant>,
    loaded_textures: HashMap<String, egui::TextureHandle>,
    missing_images: HashSet<String>,
    editor_states: HashMap<String, EditorFormatState>,
    font_caps: LoadedFontCaps,
    child_hwnds: HashMap<String, isize>,
    applied_opacities: HashMap<String, u8>,
    applied_click_through: HashMap<String, bool>,
    last_monitors: Vec<MonitorWorkArea>,
    last_monitor_check: Instant,
}

impl TempelinApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut storage: Storage,
        mut data: StoreData,
    ) -> Self {
        let font_caps = configure_fonts(&cc.egui_ctx);

        if purge_expired_trash(&mut data.notes, TRASH_RETENTION_DAYS) > 0 {
            let _ = storage.flush_now(&data);
        }

        let actual_autostart = win32::is_autostart_enabled();
        if data.settings.autostart != actual_autostart {
            data.settings.autostart = actual_autostart;
            storage.mark_dirty();
        }

        let initial_root_note = data
            .notes
            .iter()
            .find(|n| n.is_visible && n.is_active())
            .cloned();
        let initial_mode = match &initial_root_note {
            Some(note) => RootMode::Note(note.id.clone()),
            None => RootMode::Hidden,
        };

        let root_hwnd = Arc::new(AtomicIsize::new(0));
        let mut win_style_applied = false;
        let initial_pinned = initial_root_note.as_ref().is_some_and(|n| n.is_pinned);
        let mut applied_opacities = HashMap::new();
        let mut applied_click_through = HashMap::new();

        if let Some(hwnd) = win32::extract_hwnd(cc) {
            root_hwnd.store(hwnd, Ordering::Relaxed);
            win32::apply_tool_window_style(hwnd);
            win32::set_always_on_top(hwnd, initial_pinned);
            if let Some(note) = &initial_root_note {
                sync_note_click_through(
                    &note.id,
                    hwnd,
                    note.is_click_through,
                    &mut applied_click_through,
                );
                sync_note_opacity(
                    &note.id,
                    hwnd,
                    note.effective_opacity(),
                    &mut applied_opacities,
                );
            }
            win_style_applied = true;
        }

        let mut tray = TrayController::new(
            cc.egui_ctx.clone(),
            Arc::clone(&root_hwnd),
            data.settings.autostart,
        )
        .ok();
        if let Some(t) = &mut tray {
            t.sync_quick_list(&data.notes);
        }

        let data_dir = data_dir_from_storage_path(storage.path());
        let last_monitors = win32::enumerate_monitor_work_areas();

        let hotkey = HotkeyController::new(
            &data.settings.toggle_hotkey,
            &data.settings.new_note_hotkey,
            &data.settings.quick_capture_hotkey,
            cc.egui_ctx.clone(),
            Arc::clone(&root_hwnd),
        )
        .ok();

        let mut reminder = ReminderScheduler::new(cc.egui_ctx.clone(), Arc::clone(&root_hwnd));
        reminder.sync_notes(&data.notes);

        let context_watcher = ContextWatcher::new(cc.egui_ctx.clone(), Arc::clone(&root_hwnd));
        context_watcher.set_enabled(
            data.notes
                .iter()
                .any(|n| n.is_active() && n.pinned_process.is_some()),
        );

        if initial_mode == RootMode::Hidden {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        Self {
            data,
            storage,
            data_dir,
            tray,
            hotkey,
            reminder,
            context_watcher,
            clipboard: ClipboardHistory::new(cc.egui_ctx.clone()),
            root_hwnd,
            win_style_applied,
            applied_root_pinned: Some(initial_pinned),
            show_main_panel: true,
            main_panel_tab: MainPanelTab::Notes,
            main_panel_selected_idx: 0,
            main_panel_just_opened: true,
            custom_theme_draft: CustomThemeDraft::default(),
            show_quick_capture: false,
            quick_capture_draft: String::new(),
            quick_capture_just_opened: false,
            root_mode: initial_mode,
            should_exit: false,
            pending_tool_window_sync: 3,
            skip_root_geometry_sync_frames: 0,
            main_panel_search: String::new(),
            selected_tag: None,
            confirm_delete_id: None,
            confirm_empty_trash: false,
            status_message: None,
            trash_undo: None,
            main_panel_rect: None,
            focus_note_id: None,
            child_spawn_configs: HashMap::new(),
            last_viewport_rects: HashMap::new(),
            theme_picker_open: HashSet::new(),
            checklist_open: HashMap::new(),
            checklist_drafts: HashMap::new(),
            tag_editor_open: HashSet::new(),
            tag_drafts: HashMap::new(),
            reminder_editor_open: HashSet::new(),
            reminder_drafts: HashMap::new(),
            reminder_errors: HashMap::new(),
            app_pin_editor_open: HashSet::new(),
            app_pin_drafts: HashMap::new(),
            copied_feedback: HashMap::new(),
            loaded_textures: HashMap::new(),
            missing_images: HashSet::new(),
            editor_states: HashMap::new(),
            font_caps,
            child_hwnds: HashMap::new(),
            applied_opacities,
            applied_click_through,
            last_monitors,
            last_monitor_check: Instant::now(),
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    fn expire_feedback(&mut self) {
        if let Some((_, created_at)) = &self.status_message
            && created_at.elapsed() >= STATUS_BANNER_DURATION
        {
            self.status_message = None;
        }
        if self
            .trash_undo
            .as_ref()
            .is_some_and(|undo| undo.created_at.elapsed() >= TRASH_UNDO_DURATION)
        {
            self.trash_undo = None;
        }
        self.copied_feedback
            .retain(|_, copied_at| copied_at.elapsed() < COPY_FEEDBACK_DURATION);
    }

    fn schedule_repaint(&self, ctx: &egui::Context) {
        let mut next_repaint: Option<Duration> = self.storage.remaining_debounce();
        if let Some((_, status_at)) = &self.status_message {
            let rem = STATUS_BANNER_DURATION.saturating_sub(status_at.elapsed());
            next_repaint = Some(next_repaint.map_or(rem, |cur| cur.min(rem)));
        }
        if let Some(undo) = &self.trash_undo {
            let rem = TRASH_UNDO_DURATION.saturating_sub(undo.created_at.elapsed());
            next_repaint = Some(next_repaint.map_or(rem, |cur| cur.min(rem)));
        }
        for copied_at in self.copied_feedback.values() {
            let rem = COPY_FEEDBACK_DURATION.saturating_sub(copied_at.elapsed());
            next_repaint = Some(next_repaint.map_or(rem, |cur| cur.min(rem)));
        }
        if let Some(wait) = next_repaint {
            ctx.request_repaint_after(wait.max(Duration::from_millis(16)));
        }
    }
}

impl eframe::App for TempelinApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.ensure_hwnd_and_style(frame);
        self.handle_external_commands(ctx);
        if self.should_exit {
            return;
        }
        if self.last_monitor_check.elapsed() >= Duration::from_secs(3) {
            self.last_monitor_check = Instant::now();
            self.rescue_offscreen_notes(ctx);
        }
        self.reconcile_root_mode(ctx);
        self.expire_feedback();

        // Finish all viewport callbacks before changing the note list.
        let actions = self.render_viewports(ctx);
        self.apply_actions(ctx, actions);
        self.sync_background_services();
        let _ = self.storage.flush_if_due(&self.data);
        self.schedule_repaint(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.storage.remaining_debounce().is_some() {
            let _ = self.storage.flush_now(&self.data);
        }
        self.tray.take();
        self.hotkey.take();
    }
}
