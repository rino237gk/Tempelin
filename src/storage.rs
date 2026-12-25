use std::fs;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread::{self, JoinHandle};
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
    backup_worker: Option<BackupWorker>,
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
            backup_worker: None,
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

    pub fn backup_error(&self) -> Option<String> {
        lock_backup_slot(&self.backup_worker.as_ref()?.error).clone()
    }

    /// Loads the primary store, recovering the last valid copy when needed.
    pub fn load(&self) -> StoreData {
        let mut data = read_store(&self.path)
            .or_else(|_| {
                let backup = self.path.with_extension("json.bak");
                let data = read_store(&backup)?;
                let _ = atomic_copy(&backup, &self.path);
                Ok::<_, io::Error>(data)
            })
            .unwrap_or_else(|_| StoreData::default_initial());
        if data.themes.is_empty() {
            data.themes = default_themes();
        }
        data
    }

    /// Writes `data` atomically to disk using a sibling temporary file.
    pub fn save(&self, data: &StoreData) -> io::Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        match fs::read(&self.path) {
            Ok(previous) if serde_json::from_slice::<StoreData>(&previous).is_ok() => {
                atomic_write(&self.path.with_extension("json.bak"), |file| {
                    file.write_all(&previous)
                })?;
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }

        atomic_write(&self.path, |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut writer, data).map_err(io::Error::from)?;
            writer.flush()
        })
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

        self.flush_now(data)?;
        Ok(true)
    }

    /// Immediately writes state to disk and clears any pending debounce timer.
    pub fn flush_now(&mut self, data: &StoreData) -> io::Result<()> {
        if let Err(err) = self.save(data) {
            self.mark_dirty();
            return Err(err);
        }
        self.dirty_since = None;
        let destination = data.settings.backup_dir.as_deref().map(PathBuf::from);
        if destination.is_some() && self.backup_worker.is_none() {
            self.backup_worker = Some(BackupWorker::new(self.path.clone())?);
        }
        if let Some(worker) = &self.backup_worker {
            worker.schedule(destination);
        }
        Ok(())
    }
}

fn read_store(path: &Path) -> io::Result<StoreData> {
    let file = fs::File::open(path)?;
    serde_json::from_reader(BufReader::new(file)).map_err(io::Error::from)
}

fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let mut temporary_name = path.as_os_str().to_os_string();
    temporary_name.push(".tmp");
    let temporary_path = PathBuf::from(temporary_name);
    let mut file = fs::File::create(&temporary_path)?;
    write(&mut file)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary_path, path)
}

fn atomic_copy(source: &Path, destination: &Path) -> io::Result<()> {
    let mut source = fs::File::open(source)?;
    atomic_write(destination, |file| io::copy(&mut source, file).map(|_| ()))
}

// The two slots contain independent, replaceable values. After poisoning we can
// still read the last value or replace it on the next backup.
fn lock_backup_slot<T>(slot: &Mutex<Option<T>>) -> MutexGuard<'_, Option<T>> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Coalesces saves into one pending backup while another copy is running.
struct BackupWorker {
    pending: Arc<Mutex<Option<PathBuf>>>,
    error: Arc<Mutex<Option<String>>>,
    wake: Option<mpsc::SyncSender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl BackupWorker {
    fn new(source: PathBuf) -> io::Result<Self> {
        let pending = Arc::new(Mutex::new(None::<PathBuf>));
        let worker_pending = Arc::clone(&pending);
        let error = Arc::new(Mutex::new(None));
        let worker_error = Arc::clone(&error);
        let (wake, receiver) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("tempelin-backup".into())
            .spawn(move || {
                while receiver.recv().is_ok() {
                    let destination = lock_backup_slot(&worker_pending).take();
                    if let Some(destination) = destination {
                        let error = sync_backup(&source, &destination)
                            .err()
                            .map(|err| err.to_string());
                        *lock_backup_slot(&worker_error) = error;
                    }
                }
            })?;
        Ok(Self {
            pending,
            error,
            wake: Some(wake),
            thread: Some(thread),
        })
    }

    fn schedule(&self, destination: Option<PathBuf>) {
        *lock_backup_slot(&self.pending) = destination;
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
    }
}

impl Drop for BackupWorker {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn sync_backup(source: &Path, destination: &Path) -> io::Result<()> {
    let source_dir = crate::images::data_dir_from_storage_path(source);
    fs::create_dir_all(destination)?;
    let canonical_source = source_dir.canonicalize()?;
    let canonical_destination = destination.canonicalize()?;
    if canonical_destination == canonical_source
        || canonical_destination.starts_with(canonical_source.join("images"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Pilih folder backup di luar folder data Tempelin dan images/.",
        ));
    }

    // Hold the published JSON open so a further save cannot change this snapshot.
    let mut notes = fs::File::open(source)?;
    let target_images = destination.join("images");
    fs::create_dir_all(&target_images)?;
    match fs::read_dir(source_dir.join("images")) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if !entry.file_type()?.is_file() {
                    continue;
                }
                let target = target_images.join(entry.file_name());
                let metadata = entry.metadata()?;
                if fs::metadata(&target).is_ok_and(|existing| {
                    existing.len() == metadata.len()
                        && existing
                            .modified()
                            .ok()
                            .zip(metadata.modified().ok())
                            .is_some_and(|(to, from)| to >= from)
                }) {
                    continue;
                }
                atomic_copy(&entry.path(), &target)?;
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    atomic_write(&destination.join("notes.json"), |file| {
        io::copy(&mut notes, file).map(|_| ())
    })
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
    fn corrupt_primary_recovers_last_valid_backup() {
        let dir = temp_test_dir();
        let path = dir.join("notes.json");
        let storage = Storage::with_path(path.clone());
        let original = StoreData::default_initial();
        let mut latest = original.clone();
        latest.notes[0].title = "Terbaru".into();

        storage.save(&original).expect("first save");
        storage.save(&latest).expect("replace primary");
        assert_eq!(storage.load(), latest);
        assert!(!path.with_extension("json.tmp").exists());

        fs::write(&path, "{ invalid json").expect("write corrupt json");
        assert_eq!(storage.load(), original);
        assert_eq!(read_store(&path).unwrap(), original);
        assert_eq!(
            read_store(&path.with_extension("json.bak")).unwrap(),
            original
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(panic = "unwind")]
    fn poisoned_backup_slots_keep_the_last_error_and_accept_the_next_save() -> io::Result<()> {
        let dir = temp_test_dir();
        let mut storage = Storage::with_path(dir.join("local/notes.json"));
        let worker = BackupWorker::new(storage.path().to_owned())?;
        let error = Arc::clone(&worker.error);
        let result = std::panic::catch_unwind(|| {
            let _pending = lock_backup_slot(&worker.pending);
            let mut last_error = lock_backup_slot(&error);
            *last_error = Some("backup failed".into());
            panic!("poison both backup slots");
        });
        assert!(result.is_err() && error.is_poisoned() && worker.pending.is_poisoned());
        storage.backup_worker = Some(worker);
        assert_eq!(storage.backup_error().as_deref(), Some("backup failed"));

        let cloud = dir.join("cloud");
        let mut data = StoreData::default_initial();
        data.settings.backup_dir = Some(cloud.to_string_lossy().into_owned());
        storage.flush_now(&data)?;
        drop(storage); // Joins the worker before checking the result.
        assert_eq!(read_store(&cloud.join("notes.json"))?, data);
        assert!(lock_backup_slot(&error).is_none());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn debounced_cloud_backup_copies_notes_and_images_on_worker() {
        let dir = temp_test_dir();
        let local = dir.join("local");
        let cloud = dir.join("cloud");
        fs::create_dir_all(local.join("images")).unwrap();
        fs::write(local.join("images/photo.png"), b"image bytes").unwrap();

        let mut data = StoreData::default_initial();
        data.settings.backup_dir = Some(cloud.to_string_lossy().into_owned());
        let mut storage =
            Storage::with_path(local.join("notes.json")).with_debounce(Duration::ZERO);
        storage.mark_dirty();
        assert!(storage.flush_if_due(&data).unwrap());
        drop(storage); // Wait for the worker to consume its pending backup.

        assert_eq!(read_store(&cloud.join("notes.json")).unwrap(), data);
        assert_eq!(
            fs::read(cloud.join("images/photo.png")).unwrap(),
            b"image bytes"
        );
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
        assert!(
            storage
                .flush_if_due(&data)
                .expect("flush after quiet period")
        );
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
        assert!(
            notes
                .iter()
                .all(|n| n.title != "Catatan Baru" || n.deleted_at.is_some())
        );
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
