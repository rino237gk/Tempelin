#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod context_watcher;
mod hotkey;
mod images;
mod models;
mod reminder;
mod storage;
mod tray;
mod ui;
mod win32;

use eframe::egui;
use single_instance::SingleInstance;

use crate::app::{TempelinApp, viewport_title_for_note};
use crate::storage::Storage;
use crate::ui::note_window::{COLLAPSED_HEIGHT, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};

fn main() -> eframe::Result<()> {
    let instance = match SingleInstance::new("tempelin_sticky_notes_v1") {
        Ok(inst) => inst,
        Err(_) => return Ok(()),
    };
    if !instance.is_single() {
        return Ok(());
    }

    let storage = Storage::new();
    let mut data = storage.load();
    let monitors = win32::enumerate_monitor_work_areas();
    let mut repositioned = false;
    if !monitors.is_empty() {
        for note in &mut data.notes {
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
                &monitors,
                1.0,
            );
            if (nx - note.pos_x).abs() > 0.5 || (ny - note.pos_y).abs() > 0.5 {
                note.pos_x = nx;
                note.pos_y = ny;
                repositioned = true;
            }
        }
    }
    if !storage.path().exists() || repositioned {
        let _ = storage.save(&data);
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tempelin")
        .with_decorations(false)
        .with_taskbar(false)
        .with_resizable(true)
        .with_min_inner_size([MIN_NOTE_WIDTH, MIN_NOTE_HEIGHT])
        .with_inner_size([300.0, 280.0]);

    if let Some(first_visible) = data.notes.iter().find(|n| n.is_visible && n.is_active()) {
        let width = first_visible.width.max(MIN_NOTE_WIDTH);
        let min_height = if first_visible.is_collapsed {
            COLLAPSED_HEIGHT
        } else {
            MIN_NOTE_HEIGHT
        };
        let init_height = if first_visible.is_collapsed {
            COLLAPSED_HEIGHT
        } else {
            first_visible.height.max(MIN_NOTE_HEIGHT)
        };

        let initial_title = viewport_title_for_note(&first_visible.id);
        viewport = viewport
            .with_title(initial_title)
            .with_min_inner_size([MIN_NOTE_WIDTH, min_height])
            .with_inner_size([width, init_height]);

        if first_visible.pos_x.is_finite() && first_visible.pos_y.is_finite() {
            viewport = viewport.with_position([first_visible.pos_x, first_visible.pos_y]);
        }
        if first_visible.is_pinned {
            viewport = viewport.with_always_on_top();
        }
    } else {
        viewport = viewport.with_visible(false);
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "Tempelin",
        options,
        Box::new(move |cc| Ok(Box::new(TempelinApp::new(cc, storage, data)))),
    )
}
