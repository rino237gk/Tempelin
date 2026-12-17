use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as ChronoDuration, Utc};

use crate::models::{Note, StoreData};
use crate::ui::theme::default_themes;

const DEFAULT_DEBOUNCE_MS: u64 = 500;
pub const TRASH_RETENTION_DAYS: i64 = 30;

/// Manages loading and debounced JSON persistence for Tempelin state.
pub struct Storage {
    path: PathBuf,
    dirty_since: Option<Instant>,
    debounce: Duration,
}

impl Storage {
    /// Resolves `%APPDATA%\Tempelin\notes.json` (or falls back to `./notes.json`).
    pub fn new() -> Self {
        let path = directories::BaseDirs::new()
            .map(|b| b.config_dir().join("Tempelin").join("notes.json"))
            .unwrap_or_else(|| PathBuf::from("notes.json"));

        Self::with_path(path)
    }

    /// Creates a storage instance targeting a custom path (useful for tests).
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            dirty_since: None,
            debounce: Duration::from_millis(DEFAULT_DEBOUNCE_MS),
        }
    }

    #[cfg(test)]
    pub fn with_debounce(mut self, debounce: Duration) -> Self {
        self.debounce = debounce;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads state from disk, or returns initial defaults if missing or corrupt.
    pub fn load(&self) -> StoreData {
        if !self.path.exists() {
            return StoreData::default_initial();
        }

        let raw = match fs::read_to_string(&self.path) {
            Ok(content) => content,
            Err(_) => return StoreData::default_initial(),
        };

        match serde_json::from_str::<StoreData>(&raw) {
            Ok(mut data) => {
                if data.themes.is_empty() {
                    data.themes = default_themes();
                }
                data
            }
            Err(_) => {
                // Preserve corrupt JSON before falling back so user data is not silently lost.
                let backup_path = self.path.with_extension("json.bak");
                let _ = fs::copy(&self.path, backup_path);
                StoreData::default_initial()
            }
        }
    }

    /// Writes `data` atomically to disk using a sibling temporary file.
    pub fn save(&self, data: &StoreData) -> io::Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let json = serde_json::to_string_pretty(data)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes())?;

        // `fs::rename` on Windows fails when the target file already exists.
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }

        if fs::rename(&tmp_path, &self.path).is_err() {
            fs::write(&self.path, json.as_bytes())?;
            let _ = fs::remove_file(&tmp_path);
        }

        Ok(())
    }

    /// Marks the state dirty and resets the 500 ms debounce timer (true debounce).
    pub fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    pub fn remaining_debounce(&self) -> Option<Duration> {
        self.dirty_since
            .map(|since| self.debounce.saturating_sub(since.elapsed()))
    }

    /// Flushes state to disk if the debounce interval has elapsed since the last dirty mark.
    pub fn flush_if_due(&mut self, data: &StoreData) -> io::Result<bool> {
        let Some(since) = self.dirty_since else {
            return Ok(false);
        };

        if since.elapsed() < self.debounce {
            return Ok(false);
        }

        self.save(data)?;
        self.dirty_since = None;
        Ok(true)
    }

    /// Immediately writes state to disk and clears any pending debounce timer.
    pub fn flush_now(&mut self, data: &StoreData) -> io::Result<()> {
        self.save(data)?;
        self.dirty_since = None;
        Ok(())
    }
}

impl Default for Storage {
    fn default() -> Self {
        Self::new()
    }
}

/// Removes trashed notes older than `retention_days`. Returns the number of purged notes.
pub fn purge_expired_trash(notes: &mut Vec<Note>, retention_days: i64) -> usize {
    let cutoff = Utc::now() - ChronoDuration::days(retention_days);
    let before = notes.len();
    notes.retain(|note| {
        let Some(deleted_at) = note.deleted_at.as_deref() else {
            return true;
        };
        match DateTime::parse_from_rfc3339(deleted_at) {
            Ok(dt) => dt.with_timezone(&Utc) >= cutoff,
            Err(_) => true,
        }
    });
    before - notes.len()
}

/// Exports the full `StoreData` backup as pretty-printed JSON.
pub fn export_store_json(data: &StoreData, path: &Path) -> io::Result<()> {
    let json = serde_json::to_string_pretty(data)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    fs::write(path, json.as_bytes())
}

/// Formats all active (non-trashed, non-archived) notes into a single readable Markdown document.
pub fn format_notes_markdown(notes: &[Note]) -> String {
    let mut active: Vec<&Note> = notes.iter().filter(|n| n.is_active()).collect();
    active.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    if active.is_empty() {
        return String::from("# Tempelin Notes\n\n_Tidak ada catatan aktif._\n");
    }

    let mut sections = Vec::with_capacity(active.len());
    for note in active {
        let mut section = String::new();
        let title = if note.title.trim().is_empty() {
            "Tanpa Judul"
        } else {
            note.title.trim()
        };
        section.push_str("# ");
        section.push_str(title);
        section.push('\n');

        if !note.tags.is_empty() {
            let tags_line: Vec<String> = note.tags.iter().map(|t| format!("#{t}")).collect();
            section.push_str(&format!("\n_Tags: {}_\n", tags_line.join(", ")));
        }

        if !note.content.trim().is_empty() {
            section.push('\n');
            section.push_str(note.content.trim_end());
            section.push('\n');
        }

        if !note.checklist.is_empty() {
            let mut items = note.checklist.clone();
            items.sort_by_key(|c| c.sort_order);
            section.push('\n');
            for item in items {
                let mark = if item.is_checked { "x" } else { " " };
                section.push_str(&format!("- [{mark}] {}\n", item.label));
            }
        }

        sections.push(section);
    }

    sections.join("\n---\n\n")
}

/// Exports active (non-trashed) notes to a Markdown file.
pub fn export_notes_markdown(notes: &[Note], path: &Path) -> io::Result<()> {
    let md = format_notes_markdown(notes);
    fs::write(path, md.as_bytes())
}

/// Reads and parses a `StoreData` JSON backup file.
pub fn import_store_json(path: &Path) -> Result<StoreData, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Gagal membaca file: {e}"))?;
    let mut data: StoreData =
        serde_json::from_str(&raw).map_err(|e| format!("Format JSON tidak valid: {e}"))?;
    if data.themes.is_empty() {
        data.themes = default_themes();
    }
    Ok(data)
}

/// Non-destructively merges imported notes and themes into `current`, returning count of added/updated notes.
pub fn merge_imported_data(current: &mut StoreData, imported: StoreData) -> usize {
    for theme in imported.themes {
        if !current.themes.iter().any(|t| t.id == theme.id) {
            current.themes.push(theme);
        }
    }

    let mut changed_count = 0;
    for incoming in imported.notes {
        if let Some(existing) = current.notes.iter_mut().find(|n| n.id == incoming.id) {
            if incoming.updated_at > existing.updated_at {
                *existing = incoming;
                changed_count += 1;
            }
        } else {
            current.notes.push(incoming);
            changed_count += 1;
        }
    }
    changed_count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use uuid::Uuid;

    fn temp_test_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tempelin_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = temp_test_dir();
        let path = dir.join("notes.json");
        let storage = Storage::with_path(path.clone());

        let mut data = StoreData::default_initial();
        data.notes[0].title = "Belanja".to_owned();
        data.notes[0].is_pinned = true;

        storage.save(&data).expect("save StoreData");
        let loaded = storage.load();

        assert_eq!(loaded, data);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_creates_backup_and_falls_back() {
        let dir = temp_test_dir();
        let path = dir.join("notes.json");
        fs::write(&path, "{ invalid json").expect("write corrupt json");

        let storage = Storage::with_path(path.clone());
        let loaded = storage.load();

        assert_eq!(loaded.notes.len(), 1);
        assert!(path.with_extension("json.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn debounced_flush_waits_before_saving() {
        let dir = temp_test_dir();
        let path = dir.join("notes.json");
        let mut storage = Storage::with_path(path.clone()).with_debounce(Duration::from_millis(80));
        let data = StoreData::default_initial();

        storage.mark_dirty();
        assert!(storage.remaining_debounce().is_some());
        assert!(!storage.flush_if_due(&data).expect("flush before debounce"));
        assert!(!path.exists());

        thread::sleep(Duration::from_millis(50));
        storage.mark_dirty();
        thread::sleep(Duration::from_millis(50));
        assert!(
            !storage
                .flush_if_due(&data)
                .expect("debounce timer should have reset on second edit")
        );
        assert!(!path.exists());

        thread::sleep(Duration::from_millis(50));
        assert!(storage.flush_if_due(&data).expect("flush after quiet period"));
        assert!(storage.remaining_debounce().is_none());
        assert!(path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn purge_expired_trash_keeps_active_and_recent_notes() {
        let mut active = Note::new("yellow", 0);
        active.title = "Active".to_owned();

        let mut recent_trash = Note::new("blue", 1);
        recent_trash.deleted_at = Some((Utc::now() - ChronoDuration::days(5)).to_rfc3339());

        let mut expired_trash = Note::new("green", 2);
        expired_trash.deleted_at = Some((Utc::now() - ChronoDuration::days(31)).to_rfc3339());

        let mut notes = vec![active, recent_trash, expired_trash];
        let purged = purge_expired_trash(&mut notes, TRASH_RETENTION_DAYS);

        assert_eq!(purged, 1);
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().all(|n| n.title != "Catatan Baru" || n.deleted_at.is_some()));
    }

    #[test]
    fn export_import_and_markdown_formatting_work_and_skip_trashed_notes() {
        let dir = temp_test_dir();
        let json_path = dir.join("backup.json");
        let md_path = dir.join("notes.md");

        let mut data = StoreData::default_initial();
        data.notes[0].title = "Belanja".to_owned();
        data.notes[0].content = "Beli beras".to_owned();
        data.notes[0].add_tag("harian");
        data.notes[0].add_checklist_item("Telur");

        let mut trashed = Note::new("pink", 1);
        trashed.title = "Terhapus".to_owned();
        trashed.move_to_trash();
        data.notes.push(trashed);

        let mut archived = Note::new("blue", 2);
        archived.title = "Diarsipkan".to_owned();
        archived.archive();
        data.notes.push(archived);

        export_store_json(&data, &json_path).expect("export json");
        export_notes_markdown(&data.notes, &md_path).expect("export md");

        let md = fs::read_to_string(&md_path).expect("read exported md");
        assert!(md.contains("# Belanja"));
        assert!(md.contains("_Tags: #harian_"));
        assert!(md.contains("- [ ] Telur"));
        assert!(!md.contains("Terhapus"));
        assert!(!md.contains("Diarsipkan"));

        let imported = import_store_json(&json_path).expect("import json");
        let mut target = StoreData::default_initial();
        let merged = merge_imported_data(&mut target, imported);
        assert_eq!(merged, 3);
        assert_eq!(target.notes.len(), 4);

        let _ = fs::remove_dir_all(&dir);
    }
}
