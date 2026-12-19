use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::Duration;

use eframe::egui;

const POLL_INTERVAL: Duration = Duration::from_millis(750);
const HISTORY_LIMIT: usize = 20;
const MAX_ENTRY_BYTES: usize = 256 * 1024;

pub struct ClipboardHistory {
    items: Arc<Mutex<VecDeque<String>>>,
    visible: Arc<AtomicBool>,
    _stop: mpsc::Sender<()>,
}

impl ClipboardHistory {
    pub fn new(ctx: egui::Context) -> Self {
        let items = Arc::new(Mutex::new(VecDeque::with_capacity(HISTORY_LIMIT)));
        let visible = Arc::new(AtomicBool::new(false));
        let worker_items = Arc::clone(&items);
        let worker_visible = Arc::clone(&visible);
        let (stop, receiver) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("tempelin-clipboard".into())
            .spawn(move || {
                let mut clipboard = arboard::Clipboard::new().ok();
                let mut last_sequence = None;
                loop {
                    let sequence = clipboard_sequence();
                    if sequence.is_none() || sequence != last_sequence {
                        if clipboard.is_none() {
                            clipboard = arboard::Clipboard::new().ok();
                        }
                        if let Some(clipboard) = &mut clipboard {
                            match clipboard.get_text() {
                                Ok(text) => {
                                    last_sequence = sequence;
                                    let changed =
                                        push_text(&mut worker_items.lock().unwrap(), text);
                                    if changed && worker_visible.load(Ordering::Relaxed) {
                                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                                    }
                                }
                                Err(arboard::Error::ContentNotAvailable) => {
                                    last_sequence = sequence
                                }
                                Err(_) => {} // Retry if another application has the clipboard open.
                            }
                        }
                    }
                    if receiver.recv_timeout(POLL_INTERVAL) != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
            });
        Self {
            items,
            visible,
            _stop: stop,
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Relaxed);
    }

    pub fn items(&self) -> MutexGuard<'_, VecDeque<String>> {
        self.items.lock().unwrap()
    }
}

fn push_text(items: &mut VecDeque<String>, text: String) -> bool {
    if text.len() > MAX_ENTRY_BYTES || text.trim().is_empty() || items.front() == Some(&text) {
        return false;
    }
    if items.len() == HISTORY_LIMIT {
        items.pop_back();
    }
    items.push_front(text);
    true
}

#[cfg(windows)]
fn clipboard_sequence() -> Option<u32> {
    // Windows provides a change counter without opening or reading the clipboard.
    let sequence = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (sequence != 0).then_some(sequence)
}

#[cfg(not(windows))]
fn clipboard_sequence() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_latest_twenty_nonempty_entries_and_ignores_consecutive_duplicates() {
        let mut items = VecDeque::new();
        assert!(!push_text(&mut items, " \n".into()));
        for n in 0..25 {
            assert!(push_text(&mut items, n.to_string()));
            assert!(!push_text(&mut items, n.to_string()));
        }
        assert_eq!(items.len(), HISTORY_LIMIT);
        assert_eq!(items.front().unwrap(), "24");
        assert_eq!(items.back().unwrap(), "5");
        assert!(push_text(&mut items, "20".into()));
    }
}
