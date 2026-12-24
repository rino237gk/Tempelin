use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::models::Note;
use crate::win32;

const EMBEDDED_TRAY_ICON: &[u8] = include_bytes!("../assets/tray_icon.ico");
const MAX_QUICK_LIST_NOTES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleMainPanel,
    OpenMainPanel,
    OpenQuickCapture,
    ToggleNoteFromTray(String),
    NewNote,
    ToggleShowHideAll,
    ToggleAutostart,
    Exit,
}

/// Builds up to 5 most recently updated active (non-trashed, non-archived) notes as `(id, label, is_visible)`.
pub fn build_quick_list_entries(notes: &[Note]) -> Vec<(String, String, bool)> {
    let mut active: Vec<&Note> = notes.iter().filter(|n| n.is_active()).collect();
    active.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    active
        .into_iter()
        .take(MAX_QUICK_LIST_NOTES)
        .map(|note| {
            let raw_title = note.title.trim();
            let base = if raw_title.is_empty() {
                "Tanpa Judul"
            } else {
                raw_title
            };
            let mut chars = base.chars();
            let truncated: String = chars.by_ref().take(28).collect();
            let label = if chars.next().is_some() {
                format!("{truncated}...")
            } else {
                truncated
            };
            (note.id.clone(), label, note.is_visible)
        })
        .collect()
}

/// Owns the Windows system tray icon and forwards menu/click actions to `TempelinApp`.
pub struct TrayController {
    _tray_icon: TrayIcon,
    autostart_item: CheckMenuItem,
    quick_list_submenu: Submenu,
    quick_list_map: Arc<Mutex<HashMap<MenuId, String>>>,
    last_quick_list_snapshot: Vec<(String, String, bool)>,
    rx: Receiver<TrayCommand>,
}

impl TrayController {
    /// Initializes the system tray icon and menu on the main thread.
    pub fn new(
        egui_ctx: egui::Context,
        root_hwnd: Arc<AtomicIsize>,
        initial_autostart: bool,
    ) -> Result<Self, String> {
        let menu = Menu::new();
        let manager_item = MenuItem::new("Open Notes Manager", true, None);
        let sep_manager = PredefinedMenuItem::separator();
        let new_note_item = MenuItem::new("New Note (Ctrl+Alt+N)", true, None);
        let quick_capture_item = MenuItem::new("Quick Capture (Ctrl+Shift+Space)", true, None);
        let toggle_item = MenuItem::new("Show/Hide All (Ctrl+Shift+S)", true, None);
        let quick_list_submenu = Submenu::new("Recent Notes", true);
        let sep_top = PredefinedMenuItem::separator();
        let autostart_item =
            CheckMenuItem::new("Start with Windows", true, initial_autostart, None);
        let sep_bottom = PredefinedMenuItem::separator();
        let exit_item = MenuItem::new("Exit", true, None);

        menu.append_items(&[
            &manager_item,
            &sep_manager,
            &new_note_item,
            &quick_capture_item,
            &toggle_item,
            &quick_list_submenu,
            &sep_top,
            &autostart_item,
            &sep_bottom,
            &exit_item,
        ])
        .map_err(|e| format!("Failed to build tray menu: {e}"))?;

        let (rgba, width, height) = decode_ico_to_rgba(EMBEDDED_TRAY_ICON)?;
        let icon = Icon::from_rgba(rgba, width, height)
            .map_err(|e| format!("Failed to create tray icon: {e}"))?;

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Tempelin — Sticky Notes")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Failed to initialize TrayIcon: {e}"))?;

        let (tx, rx) = mpsc::channel();
        let manager_id = manager_item.id().clone();
        let new_note_id = new_note_item.id().clone();
        let quick_capture_id = quick_capture_item.id().clone();
        let toggle_id = toggle_item.id().clone();
        let autostart_id = autostart_item.id().clone();
        let exit_id = exit_item.id().clone();
        let quick_list_map: Arc<Mutex<HashMap<MenuId, String>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let event_quick_map = Arc::clone(&quick_list_map);

        let menu_tx = tx.clone();
        let menu_ctx = egui_ctx.clone();
        let menu_hwnd = Arc::clone(&root_hwnd);
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let cmd = if event.id == manager_id {
                Some(TrayCommand::ToggleMainPanel)
            } else if event.id == new_note_id {
                Some(TrayCommand::NewNote)
            } else if event.id == quick_capture_id {
                Some(TrayCommand::OpenQuickCapture)
            } else if event.id == toggle_id {
                Some(TrayCommand::ToggleShowHideAll)
            } else if event.id == autostart_id {
                Some(TrayCommand::ToggleAutostart)
            } else if event.id == exit_id {
                Some(TrayCommand::Exit)
            } else {
                event_quick_map
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&event.id).cloned())
                    .map(TrayCommand::ToggleNoteFromTray)
            };

            if let Some(cmd) = cmd {
                let _ = menu_tx.send(cmd);
                wake_eframe_loop(&menu_ctx, &menu_hwnd);
            }
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let is_open_trigger = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if is_open_trigger {
                let _ = tx.send(TrayCommand::OpenMainPanel);
                wake_eframe_loop(&egui_ctx, &root_hwnd);
            }
        }));

        Ok(Self {
            _tray_icon: tray_icon,
            autostart_item,
            quick_list_submenu,
            quick_list_map,
            last_quick_list_snapshot: Vec::new(),
            rx,
        })
    }

    pub fn set_autostart_checked(&self, checked: bool) {
        self.autostart_item.set_checked(checked);
    }

    /// Rebuilds the "Recent Notes" submenu only when the 5-item snapshot changes.
    pub fn sync_quick_list(&mut self, notes: &[Note]) {
        let snapshot = build_quick_list_entries(notes);
        if snapshot == self.last_quick_list_snapshot && !self.quick_list_submenu.items().is_empty()
        {
            return;
        }

        while self.quick_list_submenu.remove_at(0).is_some() {}

        let mut new_map = HashMap::new();
        if snapshot.is_empty() {
            let empty_item = MenuItem::new("(Belum ada catatan)", false, None);
            let _ = self.quick_list_submenu.append(&empty_item);
        } else {
            for (id, label, is_visible) in &snapshot {
                let item = CheckMenuItem::new(label, true, *is_visible, None);
                new_map.insert(item.id().clone(), id.clone());
                let _ = self.quick_list_submenu.append(&item);
            }
        }

        if let Ok(mut guard) = self.quick_list_map.lock() {
            *guard = new_map;
        }
        self.last_quick_list_snapshot = snapshot;
    }

    pub fn try_recv(&self) -> Option<TrayCommand> {
        self.rx.try_recv().ok()
    }
}

/// Wakes eframe's event loop when the root window is hidden via `Visible(false)`.
pub(crate) fn wake_eframe_loop(ctx: &egui::Context, root_hwnd: &AtomicIsize) {
    let hwnd = root_hwnd.load(Ordering::Relaxed);
    if hwnd != 0 && !win32::is_window_visible(hwnd) {
        win32::show_window(hwnd, true);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    }
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    ctx.request_repaint();
}

/// Decodes a single-image 32-bit uncompressed Windows `.ico` file into top-down RGBA pixels.
pub fn decode_ico_to_rgba(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    if bytes.len() < 22 {
        return Err("ICO file too small for header".to_owned());
    }

    let ico_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]);
    if ico_type != 1 || count == 0 {
        return Err("Unsupported ICO header".to_owned());
    }

    let width = match bytes[6] {
        0 => 256u32,
        w => w as u32,
    };
    let height = match bytes[7] {
        0 => 256u32,
        h => h as u32,
    };
    let image_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]) as usize;
    let image_offset = u32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize;

    if image_offset + image_size > bytes.len() || image_size < 40 {
        return Err("ICO image bounds out of range".to_owned());
    }

    let dib = &bytes[image_offset..image_offset + image_size];
    let dib_header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    let bit_count = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);

    if dib_header_size < 40 || bit_count != 32 || compression != 0 {
        return Err("Only uncompressed 32-bit BGRA ICO icons are supported".to_owned());
    }

    let pixel_bytes_needed = (width as usize) * (height as usize) * 4;
    if dib_header_size + pixel_bytes_needed > dib.len() {
        return Err("ICO pixel buffer truncated".to_owned());
    }

    let xor_pixels = &dib[dib_header_size..dib_header_size + pixel_bytes_needed];
    let mut rgba = vec![0u8; pixel_bytes_needed];
    let row_stride = (width as usize) * 4;

    // DIB XOR masks are stored bottom-up in BGRA order; flip vertically and swap B/R.
    for row in 0..height as usize {
        let src_row = (height as usize - 1) - row;
        let src_offset = src_row * row_stride;
        let dst_offset = row * row_stride;

        for col in 0..width as usize {
            let s = src_offset + col * 4;
            let d = dst_offset + col * 4;
            rgba[d] = xor_pixels[s + 2];
            rgba[d + 1] = xor_pixels[s + 1];
            rgba[d + 2] = xor_pixels[s];
            rgba[d + 3] = xor_pixels[s + 3];
        }
    }

    Ok((rgba, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icon_decodes_to_valid_32x32_rgba() {
        let (rgba, width, height) =
            decode_ico_to_rgba(EMBEDDED_TRAY_ICON).expect("decode embedded tray_icon.ico");
        assert_eq!(width, 32);
        assert_eq!(height, 32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }

    #[test]
    fn build_quick_list_entries_filters_trashed_and_archived_and_caps_at_five() {
        let mut notes = Vec::new();
        for idx in 0..8 {
            let mut n = Note::new("yellow", idx);
            n.title = format!("Note {idx}");
            n.updated_at = format!("2026-12-17T10:0{idx}:00Z");
            n.is_visible = idx % 2 == 0;
            if idx == 6 {
                n.move_to_trash();
            } else if idx == 7 {
                n.archive();
            }
            notes.push(n);
        }

        let entries = build_quick_list_entries(&notes);
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].1, "Note 5");
        assert_eq!(entries[4].1, "Note 1");
        assert!(!entries.iter().any(|e| e.1 == "Note 6" || e.1 == "Note 7"));
    }
}
