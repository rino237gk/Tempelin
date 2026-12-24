use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::clipboard::ClipboardHistory;
use crate::context_watcher::ContextWatcher;
use crate::hotkey::{HotkeyCommand, HotkeyController};
use crate::images::{
    data_dir_from_storage_path, delete_image_if_unreferenced, import_image_bytes,
    import_image_file, load_color_image, try_paste_clipboard_image,
};
use crate::models::{
    Note, NoteTemplate, NoteTheme, StoreData, format_note_for_clipboard, now_iso8601,
};
use crate::reminder::{ReminderScheduler, TriggeredReminder};
use crate::storage::{
    Storage, TRASH_RETENTION_DAYS, export_notes_markdown, export_store_json, import_store_json,
    merge_imported_data, purge_expired_trash,
};
use crate::tray::{TrayCommand, TrayController};
use crate::ui::main_panel::{
    CustomThemeDraft, MAIN_PANEL_DEFAULT_HEIGHT, MAIN_PANEL_DEFAULT_WIDTH, MAIN_PANEL_MIN_HEIGHT,
    MAIN_PANEL_MIN_WIDTH, MainPanelTab, render_main_panel,
};
use crate::ui::note_window::{
    COLLAPSED_HEIGHT, DroppedImageInput, EditorFormatState, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH,
    NoteUiPanels, render_note_window,
};
use crate::ui::quick_capture::{
    QUICK_CAPTURE_HEIGHT, QUICK_CAPTURE_WIDTH, render_quick_capture,
};
use crate::ui::theme::{LoadedFontCaps, configure_fonts, resolve_theme};
use crate::win32::{self, EDGE_SNAP_THRESHOLD_PX, MonitorWorkArea};

pub fn viewport_title_for_note(note_id: &str) -> String {
    format!("Tempelin::{note_id}")
}

pub fn main_panel_viewport_title() -> &'static str {
    "Tempelin::MainPanel"
}

pub fn quick_capture_viewport_title() -> &'static str {
    "Tempelin::QuickCapture"
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RootMode {
    Hidden,
    MainPanel,
    QuickCapture,
    Note(String),
}

#[derive(Debug, Clone, Copy)]
struct ChildSpawnConfig {
    pos_x: f32,
    pos_y: f32,
    width: f32,
    height: f32,
    min_height: f32,
    is_pinned: bool,
}

const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1800);
const STATUS_BANNER_DURATION: Duration = Duration::from_secs(4);
const TRASH_UNDO_DURATION: Duration = Duration::from_secs(6);

struct TrashUndo {
    note_id: String,
    was_visible: bool,
    was_archived: bool,
    was_click_through: bool,
    created_at: Instant,
}

#[derive(Debug, Default)]
struct ViewportPassOutcome {
    hide_requested: bool,
    archive_requested: bool,
    soft_delete_requested: bool,
    open_main_panel: bool,
    open_theme_creator: bool,
    toggle_word_count: bool,
    close_requested: bool,
    remove_image: Option<String>,
}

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
    pub fn new(cc: &eframe::CreationContext<'_>, mut storage: Storage, mut data: StoreData) -> Self {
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

        let mut reminder =
            ReminderScheduler::new(cc.egui_ctx.clone(), Arc::clone(&root_hwnd));
        reminder.sync_notes(&data.notes);

        let context_watcher =
            ContextWatcher::new(cc.egui_ctx.clone(), Arc::clone(&root_hwnd));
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

    fn root_note_id(&self) -> Option<&str> {
        match &self.root_mode {
            RootMode::Note(id) => Some(id.as_str()),
            _ => None,
        }
    }

    fn reconcile_root_mode(&mut self, ctx: &egui::Context) {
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

    fn ensure_hwnd_and_style(&mut self, frame: &eframe::Frame) {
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
                let child_hwnd = self
                    .child_hwnds
                    .get(&child_note.id)
                    .copied()
                    .or_else(|| {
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

    fn sync_root_always_on_top(&mut self, ctx: &egui::Context, pinned: bool) {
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

    fn spawn_new_note(&mut self, ctx: &egui::Context) {
        self.spawn_new_note_from_template(ctx, NoteTemplate::Blank);
    }

    fn spawn_new_note_from_template(&mut self, ctx: &egui::Context, template: NoteTemplate) {
        let theme_id = self.data.settings.default_theme_id.clone();
        let active_count = self.data.notes.iter().filter(|n| n.is_active()).count();
        let note = Note::from_template(template, theme_id, active_count);
        let note_id = note.id.clone();
        self.data.notes.push(note);
        self.focus_note_id = Some(note_id);
        self.pending_tool_window_sync = 3;
        self.reconcile_root_mode(ctx);
        let _ = self.storage.flush_now(&self.data);
    }

    fn toggle_show_hide_all(&mut self, ctx: &egui::Context) {
        let any_visible = self
            .data
            .notes
            .iter()
            .any(|n| n.is_visible && n.is_active());
        if any_visible {
            for note in &mut self.data.notes {
                if note.is_active() {
                    note.is_visible = false;
                }
            }
            self.child_spawn_configs.clear();
            self.child_hwnds.clear();
            self.applied_opacities.clear();
            self.applied_click_through.clear();
            self.last_viewport_rects.clear();
        } else {
            let has_active = self.data.notes.iter().any(|n| n.is_active());
            if !has_active {
                let theme_id = self.data.settings.default_theme_id.clone();
                self.data.notes.push(Note::new(theme_id, 0));
            }
            for note in &mut self.data.notes {
                if note.is_active() {
                    note.is_visible = true;
                }
            }
            self.pending_tool_window_sync = 3;
        }
        self.reconcile_root_mode(ctx);
        self.storage.mark_dirty();
    }

    fn open_main_panel(&mut self, ctx: &egui::Context) {
        self.show_main_panel = true;
        self.main_panel_just_opened = true;
        self.reconcile_root_mode(ctx);
        let hwnd = self.root_hwnd.load(Ordering::Relaxed);
        if hwnd != 0 {
            win32::show_window(hwnd, true);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn toggle_main_panel(&mut self, ctx: &egui::Context) {
        if self.show_main_panel {
            self.show_main_panel = false;
            self.confirm_delete_id = None;
            self.confirm_empty_trash = false;
            self.reconcile_root_mode(ctx);
        } else {
            self.open_main_panel(ctx);
        }
    }

    fn open_quick_capture(&mut self, ctx: &egui::Context) {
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

    fn submit_quick_capture(&mut self, ctx: &egui::Context, text: String) {
        self.show_quick_capture = false;
        self.quick_capture_just_opened = false;
        self.spawn_note_from_text(ctx, "Catatan Kilat", text);
    }

    fn spawn_note_from_text(&mut self, ctx: &egui::Context, title: &str, text: String) {
        let theme_id = self.data.settings.default_theme_id.clone();
        let active_count = self.data.notes.iter().filter(|n| n.is_active()).count();
        let mut note = Note::new(theme_id, active_count);
        note.title = title.to_owned();
        note.content = text;
        note.is_visible = true;
        let note_id = note.id.clone();
        self.data.notes.push(note);
        self.focus_note_id = Some(note_id);
        self.pending_tool_window_sync = 3;
        self.reconcile_root_mode(ctx);
        let _ = self.storage.flush_now(&self.data);
    }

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

    fn handle_external_commands(&mut self, ctx: &egui::Context) {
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

    fn toggle_note_visibility_by_id(&mut self, ctx: &egui::Context, note_id: &str) {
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

    fn toggle_click_through_by_id(&mut self, note_id: &str) -> bool {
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
            self.child_hwnds.get(note_id).copied().or_else(|| {
                let found = win32::find_window_by_title(&viewport_title_for_note(note_id));
                if let Some(h) = found {
                    self.child_hwnds.insert(note_id.to_owned(), h);
                }
                found
            })
        };

        if let Some(h) = hwnd {
            sync_note_click_through(note_id, h, is_ghost, &mut self.applied_click_through);
            sync_note_opacity(note_id, h, eff_opacity, &mut self.applied_opacities);
        }

        self.pending_tool_window_sync = 3;
        let _ = self.storage.flush_now(&self.data);
        true
    }

    fn hide_note_by_id(&mut self, note_id: &str) {
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.is_visible = false;
            note.touch();
        }
        self.clear_runtime_note_caches(note_id);
        let _ = self.storage.flush_now(&self.data);
    }

    fn archive_note_by_id(&mut self, note_id: &str) {
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.archive();
        }
        self.clear_runtime_note_caches(note_id);
        if self.focus_note_id.as_deref() == Some(note_id) {
            self.focus_note_id = None;
        }
        let _ = self.storage.flush_now(&self.data);
    }

    fn unarchive_note_by_id(&mut self, note_id: &str, make_visible: bool) {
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

    fn soft_delete_note_by_id(&mut self, note_id: &str) {
        let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id && !n.is_trashed()) else {
            return;
        };
        self.trash_undo = Some(TrashUndo {
            note_id: note_id.to_owned(),
            was_visible: note.is_visible,
            was_archived: note.is_archived,
            was_click_through: note.is_click_through,
            created_at: Instant::now(),
        });
        note.move_to_trash();
        self.clear_runtime_note_caches(note_id);
        if self.focus_note_id.as_deref() == Some(note_id) {
            self.focus_note_id = None;
        }
        let _ = self.storage.flush_now(&self.data);
    }

    fn undo_trash(&mut self) {
        let Some(undo) = self.trash_undo.take() else {
            return;
        };
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == undo.note_id && n.is_trashed()) {
            note.restore_from_trash();
            note.is_visible = undo.was_visible;
            note.is_archived = undo.was_archived;
            note.is_click_through = undo.was_click_through;
            self.pending_tool_window_sync = 3;
            let _ = self.storage.flush_now(&self.data);
        }
    }

    fn restore_note_by_id(&mut self, note_id: &str) {
        self.clear_trash_undo_for(note_id);
        if let Some(note) = self.data.notes.iter_mut().find(|n| n.id == note_id) {
            note.restore_from_trash();
            note.is_visible = true;
        }
        self.focus_note_id = Some(note_id.to_owned());
        self.pending_tool_window_sync = 3;
        let _ = self.storage.flush_now(&self.data);
    }

    fn delete_note_forever_by_id(&mut self, note_id: &str) {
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

    fn empty_trash(&mut self) {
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

    fn rescue_offscreen_notes(&mut self, ctx: &egui::Context) {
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

    fn clear_runtime_note_caches(&mut self, note_id: &str) {
        self.child_spawn_configs.remove(note_id);
        self.child_hwnds.remove(note_id);
        self.applied_opacities.remove(note_id);
        self.applied_click_through.remove(note_id);
        self.last_viewport_rects.remove(note_id);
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

    fn clear_trash_undo_for(&mut self, note_id: &str) {
        if self.trash_undo.as_ref().is_some_and(|undo| undo.note_id == note_id) {
            self.trash_undo = None;
        }
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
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
                    self.set_status(format!("Impor selesai: {count} catatan ditambahkan/diperbarui."));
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

    fn sync_main_panel_geometry(&mut self, ctx: &egui::Context) {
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

        if let Some((_, created_at)) = &self.status_message
            && created_at.elapsed() >= STATUS_BANNER_DURATION
        {
            self.status_message = None;
        }
        if self.trash_undo.as_ref().is_some_and(|undo| undo.created_at.elapsed() >= TRASH_UNDO_DURATION) {
            self.trash_undo = None;
        }
        self.copied_feedback
            .retain(|_, copied_at| copied_at.elapsed() < COPY_FEEDBACK_DURATION);

        let mut hide_note_ids: Vec<String> = Vec::new();
        let mut archive_note_ids: Vec<String> = Vec::new();
        let mut unarchive_note_id: Option<String> = None;
        let mut soft_delete_note_id: Option<String> = None;
        let mut undo_trash_requested = false;
        let mut clipboard_note: Option<String> = None;
        let mut choose_backup_dir = false;
        let mut clear_backup_dir = false;
        let mut restore_note_id: Option<String> = None;
        let mut delete_forever_id: Option<String> = None;
        let mut empty_trash_requested = false;
        let mut open_main_panel_requested = false;
        let mut open_theme_creator_requested = false;
        let mut close_main_panel_requested = false;
        let mut spawn_template: Option<NoteTemplate> = None;
        let mut toggle_word_count_requested = false;
        let mut open_focus_note_id: Option<String> = None;
        let mut toggle_vis_note_id: Option<String> = None;
        let mut toggle_ghost_note_id: Option<String> = None;
        let mut export_json_requested = false;
        let mut export_md_requested = false;
        let mut import_json_requested = false;
        let mut add_custom_theme: Option<NoteTheme> = None;
        let mut delete_custom_theme: Option<String> = None;
        let mut removed_images: Vec<String> = Vec::new();
        let mut quick_capture_submit: Option<String> = None;
        let mut quick_capture_cancel = false;

        let root_note_id = self.root_note_id().map(str::to_owned);
        let skip_root_geom = self.skip_root_geometry_sync_frames > 0;
        if self.skip_root_geometry_sync_frames > 0 {
            self.skip_root_geometry_sync_frames -= 1;
        }

        // 1. Render Root Viewport according to active `RootMode`
        match self.root_mode.clone() {
            RootMode::MainPanel => {
                if ctx.input(|i| i.viewport().close_requested()) && !self.should_exit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    close_main_panel_requested = true;
                }
                if !skip_root_geom {
                    self.sync_main_panel_geometry(ctx);
                }

                let status_str = self.status_message.as_ref().map(|(s, _)| s.as_str());
                let backup_error = self.storage.backup_error();
                let panel_actions = render_main_panel(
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
                undo_trash_requested = panel_actions.undo_trash;
                clipboard_note = panel_actions.clipboard_note;
                choose_backup_dir = panel_actions.choose_backup_dir;
                clear_backup_dir = panel_actions.clear_backup_dir;
                if panel_actions.close_panel {
                    close_main_panel_requested = true;
                }
                if let Some(template) = panel_actions.new_note_template {
                    spawn_template = Some(template);
                }
                if let Some(id) = panel_actions.open_and_focus_note {
                    open_focus_note_id = Some(id);
                }
                if let Some(id) = panel_actions.toggle_note_visibility {
                    toggle_vis_note_id = Some(id);
                }
                if let Some(id) = panel_actions.toggle_click_through {
                    toggle_ghost_note_id = Some(id);
                }
                if let Some(id) = panel_actions.archive_note {
                    archive_note_ids.push(id);
                }
                if let Some(id) = panel_actions.unarchive_note {
                    unarchive_note_id = Some(id);
                }
                if let Some(id) = panel_actions.soft_delete_note {
                    soft_delete_note_id = Some(id);
                }
                if let Some(id) = panel_actions.restore_note {
                    restore_note_id = Some(id);
                }
                if let Some(id) = panel_actions.delete_note_forever {
                    delete_forever_id = Some(id);
                }
                if panel_actions.empty_trash {
                    empty_trash_requested = true;
                }
                if panel_actions.export_json {
                    export_json_requested = true;
                }
                if panel_actions.export_markdown {
                    export_md_requested = true;
                }
                if panel_actions.import_json {
                    import_json_requested = true;
                }
                if let Some(theme) = panel_actions.add_custom_theme {
                    add_custom_theme = Some(theme);
                }
                if let Some(theme_id) = panel_actions.delete_custom_theme {
                    delete_custom_theme = Some(theme_id);
                }
            }
            RootMode::QuickCapture => {
                if ctx.input(|i| i.viewport().close_requested()) && !self.should_exit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    quick_capture_cancel = true;
                }
                let qc_actions = render_quick_capture(
                    ctx,
                    &mut self.quick_capture_draft,
                    &mut self.quick_capture_just_opened,
                );
                if let Some(text) = qc_actions.submit_text {
                    quick_capture_submit = Some(text);
                }
                if qc_actions.cancel {
                    quick_capture_cancel = true;
                }
            }
            RootMode::Note(ref active_root_id) => {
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

                    let root_note = &mut self.data.notes[root_idx];
                    let outcome = render_and_sync_note_viewport(
                        ctx,
                        root_note,
                        &self.data.themes,
                        &self.data_dir,
                        &mut self.theme_picker_open,
                        &mut self.checklist_open,
                        &mut self.checklist_drafts,
                        &mut self.tag_editor_open,
                        &mut self.tag_drafts,
                        &mut self.reminder_editor_open,
                        &mut self.reminder_drafts,
                        &mut self.reminder_errors,
                        &mut self.app_pin_editor_open,
                        &mut self.app_pin_drafts,
                        &mut self.copied_feedback,
                        &self.loaded_textures,
                        &mut self.missing_images,
                        self.data.settings.show_word_count,
                        &mut self.editor_states,
                        self.font_caps,
                        &mut self.last_viewport_rects,
                        &mut self.child_hwnds,
                        &mut self.applied_opacities,
                        &mut self.applied_click_through,
                        &mut self.storage,
                        (root_hwnd != 0).then_some(root_hwnd),
                        skip_root_geom,
                    );
                    if outcome.close_requested && !self.should_exit {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        hide_note_ids.push(root_note.id.clone());
                    } else if outcome.hide_requested {
                        hide_note_ids.push(root_note.id.clone());
                    }
                    if outcome.archive_requested {
                        archive_note_ids.push(root_note.id.clone());
                    }
                    if outcome.soft_delete_requested && soft_delete_note_id.is_none() {
                        soft_delete_note_id = Some(root_note.id.clone());
                    }
                    if outcome.open_main_panel {
                        open_main_panel_requested = true;
                    }
                    if outcome.open_theme_creator {
                        open_theme_creator_requested = true;
                    }
                    if outcome.toggle_word_count {
                        toggle_word_count_requested = true;
                    }
                    if let Some(rel) = outcome.remove_image {
                        removed_images.push(rel);
                    }
                }
            }
            RootMode::Hidden => {
                if ctx.input(|i| i.viewport().close_requested()) && !self.should_exit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            }
        }

        // If MainPanel is open on Root while QuickCapture is requested, show QuickCapture as child viewport.
        if self.show_quick_capture && self.root_mode != RootMode::QuickCapture {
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
            let qc_draft = &mut self.quick_capture_draft;
            let qc_just_opened = &mut self.quick_capture_just_opened;
            ctx.show_viewport_immediate(qc_vp, qc_builder, |qc_ctx, _class| {
                if qc_ctx.input(|i| i.viewport().close_requested()) {
                    qc_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    quick_capture_cancel = true;
                }
                let qc_actions = render_quick_capture(qc_ctx, qc_draft, qc_just_opened);
                if let Some(text) = qc_actions.submit_text {
                    quick_capture_submit = Some(text);
                }
                if qc_actions.cancel {
                    quick_capture_cancel = true;
                }
            });
        }

        // 2. Render all other visible active notes as immediate child viewports
        for child_note in &mut self.data.notes {
            if !child_note.is_visible
                || !child_note.is_active()
                || root_note_id.as_deref() == Some(child_note.id.as_str())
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
            let themes = &self.data.themes;
            let data_dir = &self.data_dir;
            let theme_picker_open = &mut self.theme_picker_open;
            let checklist_open = &mut self.checklist_open;
            let checklist_drafts = &mut self.checklist_drafts;
            let tag_editor_open = &mut self.tag_editor_open;
            let tag_drafts = &mut self.tag_drafts;
            let reminder_editor_open = &mut self.reminder_editor_open;
            let reminder_drafts = &mut self.reminder_drafts;
            let reminder_errors = &mut self.reminder_errors;
            let app_pin_editor_open = &mut self.app_pin_editor_open;
            let app_pin_drafts = &mut self.app_pin_drafts;
            let copied_feedback = &mut self.copied_feedback;
            let loaded_textures = &self.loaded_textures;
            let missing_images = &mut self.missing_images;
            let show_word_count = self.data.settings.show_word_count;
            let editor_states = &mut self.editor_states;
            let font_caps = self.font_caps;
            let last_viewport_rects = &mut self.last_viewport_rects;
            let child_hwnds = &mut self.child_hwnds;
            let applied_opacities = &mut self.applied_opacities;
            let applied_click_through = &mut self.applied_click_through;
            let storage = &mut self.storage;
            let should_focus = self.focus_note_id.as_deref() == Some(child_note.id.as_str());
            let mut child_outcome = ViewportPassOutcome::default();

            ctx.show_viewport_immediate(vp_id, builder, |child_ctx, _class| {
                if should_focus {
                    if let Some(&h) = child_hwnds.get(&child_note.id) {
                        win32::show_window(h, true);
                    }
                    child_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }

                child_outcome = render_and_sync_note_viewport(
                    child_ctx,
                    child_note,
                    themes,
                    data_dir,
                    theme_picker_open,
                    checklist_open,
                    checklist_drafts,
                    tag_editor_open,
                    tag_drafts,
                    reminder_editor_open,
                    reminder_drafts,
                    reminder_errors,
                    app_pin_editor_open,
                    app_pin_drafts,
                    copied_feedback,
                    loaded_textures,
                    missing_images,
                    show_word_count,
                    editor_states,
                    font_caps,
                    last_viewport_rects,
                    child_hwnds,
                    applied_opacities,
                    applied_click_through,
                    storage,
                    None,
                    false,
                );
                if child_outcome.close_requested {
                    child_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
            });

            if should_focus {
                self.focus_note_id = None;
            }
            if child_outcome.close_requested || child_outcome.hide_requested {
                hide_note_ids.push(child_note.id.clone());
            }
            if child_outcome.archive_requested {
                archive_note_ids.push(child_note.id.clone());
            }
            if child_outcome.soft_delete_requested && soft_delete_note_id.is_none() {
                soft_delete_note_id = Some(child_note.id.clone());
            }
            if child_outcome.open_main_panel {
                open_main_panel_requested = true;
            }
            if child_outcome.open_theme_creator {
                open_theme_creator_requested = true;
            }
            if child_outcome.toggle_word_count {
                toggle_word_count_requested = true;
            }
            if let Some(rel) = child_outcome.remove_image {
                removed_images.push(rel);
            }
        }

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

        // 3. Apply deferred state transitions cleanly
        let mut needs_reconcile = false;

        if let Some(text) = clipboard_note {
            self.spawn_note_from_text(ctx, "Catatan Clipboard", text);
        }
        if choose_backup_dir {
            let mut dialog = rfd::FileDialog::new().set_title("Pilih Folder Backup Tempelin");
            if let Some(directory) = &self.data.settings.backup_dir {
                dialog = dialog.set_directory(directory);
            }
            if let Some(directory) = dialog.pick_folder() {
                self.set_backup_dir(Some(directory.to_string_lossy().into_owned()));
            }
        } else if clear_backup_dir {
            self.set_backup_dir(None);
        }

        if let Some(text) = quick_capture_submit {
            self.submit_quick_capture(ctx, text);
        } else if quick_capture_cancel {
            self.show_quick_capture = false;
            self.quick_capture_just_opened = false;
            needs_reconcile = true;
        }

        for rel in removed_images {
            delete_image_if_unreferenced(&self.data_dir, &rel, &self.data.notes);
            self.loaded_textures.remove(&rel);
        }

        if let Some(theme) = add_custom_theme {
            let name = theme.name.clone();
            self.data.themes.push(theme);
            let _ = self.storage.flush_now(&self.data);
            self.set_status(format!("Tema '{name}' disimpan."));
        }
        if let Some(theme_id) = delete_custom_theme {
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

        if toggle_word_count_requested {
            self.data.settings.show_word_count = !self.data.settings.show_word_count;
            self.data.settings.updated_at = now_iso8601();
            self.storage.mark_dirty();
        }
        if close_main_panel_requested {
            self.show_main_panel = false;
            self.confirm_delete_id = None;
            self.confirm_empty_trash = false;
            needs_reconcile = true;
        }
        if open_theme_creator_requested {
            self.custom_theme_draft.open = true;
            self.open_main_panel(ctx);
        } else if open_main_panel_requested {
            self.open_main_panel(ctx);
        }
        if let Some(template) = spawn_template {
            self.spawn_new_note_from_template(ctx, template);
        }

        if let Some(id) = open_focus_note_id {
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

        if let Some(id) = toggle_vis_note_id {
            self.toggle_note_visibility_by_id(ctx, &id);
        }

        if let Some(id) = toggle_ghost_note_id
            && self.toggle_click_through_by_id(&id)
        {
            needs_reconcile = true;
        }

        for id in hide_note_ids {
            self.hide_note_by_id(&id);
            needs_reconcile = true;
        }

        for id in archive_note_ids {
            self.archive_note_by_id(&id);
            needs_reconcile = true;
        }

        if let Some(id) = unarchive_note_id {
            self.unarchive_note_by_id(&id, false);
        }

        if undo_trash_requested {
            self.undo_trash();
            needs_reconcile = true;
        }
        if let Some(id) = soft_delete_note_id {
            self.soft_delete_note_by_id(&id);
            if !self.show_main_panel {
                self.open_main_panel(ctx);
            }
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            needs_reconcile = true;
        }

        if let Some(id) = restore_note_id {
            self.restore_note_by_id(&id);
            needs_reconcile = true;
        }

        if let Some(id) = delete_forever_id {
            self.delete_note_forever_by_id(&id);
            needs_reconcile = true;
        }

        if empty_trash_requested {
            self.empty_trash();
        }

        if export_json_requested {
            self.handle_export_json();
        }
        if export_md_requested {
            self.handle_export_markdown();
        }
        if import_json_requested {
            self.handle_import_json(ctx);
        }

        if needs_reconcile {
            self.reconcile_root_mode(ctx);
        }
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

        let _ = self.storage.flush_if_due(&self.data);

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

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.storage.remaining_debounce().is_some() {
            let _ = self.storage.flush_now(&self.data);
        }
        self.tray.take();
        self.hotkey.take();
    }
}

fn ensure_note_textures_loaded(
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

#[allow(clippy::too_many_arguments)]
fn render_and_sync_note_viewport(
    vp_ctx: &egui::Context,
    note: &mut Note,
    themes: &[NoteTheme],
    data_dir: &std::path::Path,
    theme_picker_open: &mut HashSet<String>,
    checklist_open: &mut HashMap<String, bool>,
    checklist_drafts: &mut HashMap<String, String>,
    tag_editor_open: &mut HashSet<String>,
    tag_drafts: &mut HashMap<String, String>,
    reminder_editor_open: &mut HashSet<String>,
    reminder_drafts: &mut HashMap<String, String>,
    reminder_errors: &mut HashMap<String, Option<String>>,
    app_pin_editor_open: &mut HashSet<String>,
    app_pin_drafts: &mut HashMap<String, String>,
    copied_feedback: &mut HashMap<String, Instant>,
    loaded_textures: &HashMap<String, egui::TextureHandle>,
    missing_images: &mut HashSet<String>,
    show_word_count: bool,
    editor_states: &mut HashMap<String, EditorFormatState>,
    font_caps: LoadedFontCaps,
    last_viewport_rects: &mut HashMap<String, (f32, f32, f32, f32)>,
    child_hwnds: &mut HashMap<String, isize>,
    applied_opacities: &mut HashMap<String, u8>,
    applied_click_through: &mut HashMap<String, bool>,
    storage: &mut Storage,
    root_hwnd: Option<isize>,
    skip_geometry_sync: bool,
) -> ViewportPassOutcome {
    let mut outcome = ViewportPassOutcome::default();
    if vp_ctx.input(|i| i.viewport().close_requested()) {
        outcome.close_requested = true;
    }

    let note_hwnd = resolve_note_hwnd(&note.id, root_hwnd, child_hwnds);
    if !skip_geometry_sync {
        sync_viewport_geometry(vp_ctx, note, note_hwnd, last_viewport_rects, storage);
    }

    let theme = resolve_theme(themes, &note.theme_id);
    let mut picker_open = theme_picker_open.contains(&note.id);
    let mut is_checklist_open = checklist_open
        .get(&note.id)
        .copied()
        .unwrap_or(!note.checklist.is_empty());
    let mut is_tag_open = tag_editor_open.contains(&note.id);
    let mut is_rem_open = reminder_editor_open.contains(&note.id);
    let mut is_app_open = app_pin_editor_open.contains(&note.id);
    let draft = checklist_drafts.entry(note.id.clone()).or_default();
    let tag_draft = tag_drafts.entry(note.id.clone()).or_default();
    let rem_draft = reminder_drafts.entry(note.id.clone()).or_default();
    let rem_error = reminder_errors.entry(note.id.clone()).or_default();
    let app_draft = app_pin_drafts.entry(note.id.clone()).or_default();
    let editor_state = editor_states.entry(note.id.clone()).or_default();
    let copied_recently = copied_feedback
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
        loaded_textures,
        editor_state,
        copied_recently,
        show_word_count,
    };

    let actions = render_note_window(vp_ctx, note, themes, &theme, panels, font_caps);

    if picker_open {
        theme_picker_open.insert(note.id.clone());
    } else {
        theme_picker_open.remove(&note.id);
    }
    let default_open = !note.checklist.is_empty();
    if is_checklist_open == default_open {
        checklist_open.remove(&note.id);
    } else if checklist_open.get(&note.id) != Some(&is_checklist_open) {
        checklist_open.insert(note.id.clone(), is_checklist_open);
    }
    if is_tag_open {
        tag_editor_open.insert(note.id.clone());
    } else {
        tag_editor_open.remove(&note.id);
    }
    if is_rem_open {
        reminder_editor_open.insert(note.id.clone());
    } else {
        reminder_editor_open.remove(&note.id);
    }
    if is_app_open {
        app_pin_editor_open.insert(note.id.clone());
    } else {
        app_pin_editor_open.remove(&note.id);
    }

    if actions.changed {
        note.touch();
        storage.mark_dirty();
    }

    if actions.copy_requested {
        vp_ctx.copy_text(format_note_for_clipboard(note));
        copied_feedback.insert(note.id.clone(), Instant::now());
    }

    if actions.toggle_lock {
        note.is_locked = !note.is_locked;
        note.touch();
        storage.mark_dirty();
    }

    if actions.toggle_privacy_blur {
        note.is_privacy_blur = !note.is_privacy_blur;
        note.touch();
        storage.mark_dirty();
    }

    if actions.paste_image_requested
        && let Ok(Some(rel_path)) = try_paste_clipboard_image(data_dir)
    {
        missing_images.remove(&rel_path);
        note.add_image(rel_path);
        storage.mark_dirty();
    }

    for dropped in actions.dropped_images {
        let saved = match dropped {
            DroppedImageInput::Path(path) => import_image_file(data_dir, &path),
            DroppedImageInput::Bytes(bytes) => import_image_bytes(data_dir, &bytes),
        };
        if let Ok(rel_path) = saved {
            missing_images.remove(&rel_path);
            note.add_image(rel_path);
            storage.mark_dirty();
        }
    }

    if let Some(rel) = actions.remove_image
        && note.remove_image(&rel)
    {
        outcome.remove_image = Some(rel);
        storage.mark_dirty();
    }

    if actions.toggle_click_through {
        note.is_click_through = !note.is_click_through;
        note.touch();
        if let Some(h) = resolve_note_hwnd(&note.id, root_hwnd, child_hwnds) {
            sync_note_click_through(&note.id, h, note.is_click_through, applied_click_through);
            sync_note_opacity(&note.id, h, note.effective_opacity(), applied_opacities);
        }
        storage.mark_dirty();
    } else if actions.opacity_changed.is_some()
        && let Some(h) = resolve_note_hwnd(&note.id, root_hwnd, child_hwnds)
    {
        sync_note_opacity(&note.id, h, note.effective_opacity(), applied_opacities);
    }

    if let Some(theme_id) = actions.selected_theme_id {
        note.theme_id = theme_id;
        note.touch();
        storage.mark_dirty();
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
        storage.mark_dirty();
    }

    if actions.toggle_collapse {
        note.is_collapsed = !note.is_collapsed;
        if note.is_collapsed {
            theme_picker_open.remove(&note.id);
            tag_editor_open.remove(&note.id);
            reminder_editor_open.remove(&note.id);
            app_pin_editor_open.remove(&note.id);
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
        last_viewport_rects.remove(&note.id);
        storage.mark_dirty();
    }

    if actions.hide_note {
        outcome.hide_requested = true;
    }
    if actions.archive_note {
        outcome.archive_requested = true;
    }
    if actions.soft_delete_note {
        outcome.soft_delete_requested = true;
    }
    if actions.open_main_panel {
        outcome.open_main_panel = true;
    }
    if actions.open_theme_creator {
        outcome.open_theme_creator = true;
    }
    if actions.toggle_word_count {
        outcome.toggle_word_count = true;
    }

    outcome
}

fn resolve_note_hwnd(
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

fn sync_note_opacity(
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

fn sync_note_click_through(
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

fn sync_viewport_geometry(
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
    let moved = prev.is_some_and(|p| (p.0 - current.0).abs() > 0.5 || (p.1 - current.1).abs() > 0.5);
    let resized =
        prev.is_some_and(|p| (p.2 - current.2).abs() > 0.5 || (p.3 - current.3).abs() > 0.5);

    if moved && let Some(h) = hwnd && let Some(work) = win32::get_monitor_work_area(h) {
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
