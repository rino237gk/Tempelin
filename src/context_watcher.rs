use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use eframe::egui;

use crate::win32;

const POLL_TICKS: usize = 4;
const TICK_SLEEP_MS: u64 = 250;

/// Returns `true` when the foreground window belongs to Tempelin itself so clicking
/// a contextual sticky note does not hide it immediately.
pub fn should_ignore_process(proc_name: &str) -> bool {
    proc_name.eq_ignore_ascii_case("tempelin.exe")
}

/// Periodically checks the active foreground process (every ~1 s when enabled) to drive
/// app-pinned contextual notes without polling when no notes use `pinned_process`.
pub struct ContextWatcher {
    has_contextual_notes: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    rx: Receiver<Option<String>>,
    _handle: Option<JoinHandle<()>>,
}

impl ContextWatcher {
    pub fn new(egui_ctx: egui::Context, root_hwnd: Arc<AtomicIsize>) -> Self {
        let has_contextual_notes = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let thread_enabled = Arc::clone(&has_contextual_notes);
        let thread_stop = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name("tempelin-context".to_owned())
            .spawn(move || {
                let mut last_external_app: Option<String> = None;

                while !thread_stop.load(Ordering::Relaxed) {
                    if thread_enabled.load(Ordering::Relaxed) {
                        let current = win32::get_foreground_process_name();
                        let ignored = current
                            .as_deref()
                            .is_some_and(should_ignore_process);
                        if !ignored && current != last_external_app {
                            last_external_app = current.clone();
                            let _ = tx.send(current);
                            crate::tray::wake_eframe_loop(&egui_ctx, &root_hwnd);
                        }
                    } else {
                        last_external_app = None;
                    }

                    for _ in 0..POLL_TICKS {
                        if thread_stop.load(Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(TICK_SLEEP_MS));
                    }
                }
            })
            .ok();

        Self {
            has_contextual_notes,
            stop_flag,
            rx,
            _handle: handle,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.has_contextual_notes.store(enabled, Ordering::Relaxed);
    }

    pub fn try_recv(&self) -> Option<Option<String>> {
        self.rx.try_recv().ok()
    }
}

impl Drop for ContextWatcher {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_ignore_process_matches_tempelin_case_insensitively() {
        assert!(should_ignore_process("tempelin.exe"));
        assert!(should_ignore_process("Tempelin.EXE"));
        assert!(!should_ignore_process("code.exe"));
    }
}
