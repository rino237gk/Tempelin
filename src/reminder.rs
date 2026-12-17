use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::{DateTime, Utc};
use eframe::egui;

use crate::models::{Note, is_reminder_due};
use crate::win32;

const POLL_TICKS: usize = 10;
const TICK_SLEEP_MS: u64 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledReminder {
    pub note_id: String,
    pub title: String,
    pub preview: String,
    pub due_at_rfc3339: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggeredReminder {
    pub note_id: String,
    pub title: String,
}

/// Drains all entries whose `due_at_rfc3339` has reached `now_utc`, leaving future entries intact.
pub fn collect_due_reminders(
    entries: &mut Vec<ScheduledReminder>,
    now_utc: DateTime<Utc>,
) -> Vec<ScheduledReminder> {
    let mut due = Vec::new();
    let mut remaining = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        if is_reminder_due(&entry.due_at_rfc3339, now_utc) {
            due.push(entry);
        } else {
            remaining.push(entry);
        }
    }
    *entries = remaining;
    due
}

/// Lightweight background scheduler polling scheduled note reminders every 5 seconds.
pub struct ReminderScheduler {
    entries: Arc<Mutex<Vec<ScheduledReminder>>>,
    last_snapshot: Vec<ScheduledReminder>,
    rx: Receiver<TriggeredReminder>,
    stop_flag: Arc<AtomicBool>,
    _handle: Option<JoinHandle<()>>,
}

impl ReminderScheduler {
    pub fn new(egui_ctx: egui::Context, root_hwnd: Arc<AtomicIsize>) -> Self {
        let entries: Arc<Mutex<Vec<ScheduledReminder>>> = Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let thread_entries = Arc::clone(&entries);
        let thread_stop = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name("tempelin-reminder".to_owned())
            .spawn(move || {
                win32::init_winrt_for_thread();

                while !thread_stop.load(Ordering::Relaxed) {
                    let due = thread_entries
                        .lock()
                        .ok()
                        .map(|mut guard| collect_due_reminders(&mut guard, Utc::now()))
                        .unwrap_or_default();

                    for item in due {
                        let toast_title = format!("Tempelin — {}", item.title);
                        let _ = win32::send_toast_notification(&toast_title, &item.preview);
                        let _ = tx.send(TriggeredReminder {
                            note_id: item.note_id,
                            title: item.title,
                        });
                        crate::tray::wake_eframe_loop(&egui_ctx, &root_hwnd);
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
            entries,
            last_snapshot: Vec::new(),
            rx,
            stop_flag,
            _handle: handle,
        }
    }

    /// Synchronizes active reminder schedules only when the note list snapshot changes.
    pub fn sync_notes(&mut self, notes: &[Note]) {
        let mut snapshot: Vec<ScheduledReminder> = notes
            .iter()
            .filter(|n| !n.is_trashed())
            .filter_map(|note| {
                let due_at = note.reminder_at.as_ref()?;
                let title = if note.title.trim().is_empty() {
                    String::from("Pengingat Catatan")
                } else {
                    note.title.trim().to_owned()
                };
                let preview = note
                    .content
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(|l| l.chars().take(100).collect())
                    .unwrap_or_else(|| String::from("Waktunya melihat catatan ini."));
                Some(ScheduledReminder {
                    note_id: note.id.clone(),
                    title,
                    preview,
                    due_at_rfc3339: due_at.clone(),
                })
            })
            .collect();
        snapshot.sort_by(|a, b| a.note_id.cmp(&b.note_id));

        if snapshot == self.last_snapshot {
            return;
        }
        if let Ok(mut guard) = self.entries.lock() {
            *guard = snapshot.clone();
        }
        self.last_snapshot = snapshot;
    }

    pub fn try_recv(&self) -> Option<TriggeredReminder> {
        self.rx.try_recv().ok()
    }
}

impl Drop for ReminderScheduler {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration as ChronoDuration;

    #[test]
    fn collect_due_reminders_drains_past_and_keeps_future_and_invalid() {
        let now = Utc::now();
        let past = (now - ChronoDuration::minutes(5)).to_rfc3339();
        let future = (now + ChronoDuration::minutes(15)).to_rfc3339();

        let mut entries = vec![
            ScheduledReminder {
                note_id: "n1".to_owned(),
                title: "Sudah Lewat".to_owned(),
                preview: "Cek".to_owned(),
                due_at_rfc3339: past,
            },
            ScheduledReminder {
                note_id: "n2".to_owned(),
                title: "Nanti".to_owned(),
                preview: "Tunggu".to_owned(),
                due_at_rfc3339: future,
            },
            ScheduledReminder {
                note_id: "n3".to_owned(),
                title: "Invalid".to_owned(),
                preview: "Skip".to_owned(),
                due_at_rfc3339: "bukan-waktu".to_owned(),
            },
        ];

        let due = collect_due_reminders(&mut entries, now);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].note_id, "n1");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|e| e.note_id == "n2"));
        assert!(entries.iter().any(|e| e.note_id == "n3"));
    }
}
