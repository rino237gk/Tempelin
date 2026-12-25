#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clipboard;
mod context_watcher;
mod hotkey;
mod images;
mod models;
mod reminder;
mod storage;
mod tray;
mod ui;
mod win32;

use std::io::{self, Write};

use eframe::egui;
use single_instance::SingleInstance;

use crate::app::{TempelinApp, viewport_title_for_note};
use crate::models::StoreData;
use crate::storage::Storage;
use crate::ui::note_window::{COLLAPSED_HEIGHT, MIN_NOTE_HEIGHT, MIN_NOTE_WIDTH};

fn log_startup_error(message: &str) {
    // The Windows GUI subsystem normally has no attached stderr in release builds.
    let line = format!("{} Tempelin: {message}", chrono::Utc::now().to_rfc3339());
    let _ = writeln!(io::stderr(), "{line}");
    if let Some(dirs) = directories::BaseDirs::new() {
        let dir = dirs.data_local_dir().join("Tempelin");
        let result = std::fs::create_dir_all(&dir)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("startup.log"))
            })
            .and_then(|mut file| writeln!(file, "{line}"));
        if let Err(err) = result {
            let _ = writeln!(io::stderr(), "Tempelin: gagal menulis startup.log: {err}");
        }
    }
}

fn main() -> eframe::Result<()> {
    let instance = match SingleInstance::new("tempelin_sticky_notes_v1") {
        Ok(inst) => inst,
        Err(err) => {
            log_startup_error(&format!(
                "Gagal memeriksa instance tunggal, aplikasi berhenti: {err}"
            ));
            return Ok(());
        }
    };
    if !instance.is_single() {
        return Ok(());
    }

    let mut storage = Storage::new();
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
    if (!storage.path().exists() || repositioned)
        && let Err(err) = storage.flush_now(&data)
    {
        log_startup_error(&format!(
            "Gagal menyelesaikan penyimpanan awal atau menjadwalkan backup untuk {}: {err}",
            storage.path().display()
        ));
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

    run_tempelin(options, storage, data)
}

fn run_tempelin(
    options: eframe::NativeOptions,
    storage: Storage,
    data: StoreData,
) -> eframe::Result<()> {
    #[cfg(windows)]
    let (storage, data) = {
        let mut state = Some((storage, data));
        let result = eframe::run_native(
            "Tempelin",
            windows_renderer_options(options.clone()),
            Box::new(|cc| {
                let (storage, data) = state.take().ok_or("Tempelin was already initialized")?;
                Ok(Box::new(TempelinApp::new(cc, storage, data)))
            }),
        );
        match (result, state) {
            (Err(eframe::Error::Wgpu(_)), Some(state)) => state,
            (result, _) => return result,
        }
    };

    // Keep Glow available if Direct3D fails to initialize before Tempelin starts.
    eframe::run_native(
        "Tempelin",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            ..options
        },
        Box::new(move |cc| Ok(Box::new(TempelinApp::new(cc, storage, data)))),
    )
}

#[cfg(windows)]
fn windows_renderer_options(mut options: eframe::NativeOptions) -> eframe::NativeOptions {
    use eframe::egui_wgpu::WgpuSetupCreateNew;
    use std::sync::Arc;

    let mut setup = WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    // WARP has a smaller idle working set for our small, event-driven 2D windows.
    // Use another compatible Direct3D adapter if WARP is unavailable.
    setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
        adapters
            .iter()
            .filter(|adapter| surface.is_none_or(|surface| adapter.is_surface_supported(surface)))
            .min_by_key(|adapter| adapter.get_info().device_type != wgpu::DeviceType::Cpu)
            .cloned()
            .ok_or_else(|| "No Direct3D 12 adapter supports the Tempelin window".into())
    }));
    let default_descriptor = setup.device_descriptor;
    setup.device_descriptor = Arc::new(move |adapter| {
        let mut descriptor = default_descriptor(adapter);
        descriptor.memory_hints = wgpu::MemoryHints::MemoryUsage;
        descriptor
    });

    options.renderer = eframe::Renderer::Wgpu;
    options.wgpu_options.wgpu_setup = setup.into();
    options.wgpu_options.desired_maximum_frame_latency = Some(1);
    options
}
