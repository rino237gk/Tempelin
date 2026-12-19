use std::collections::VecDeque;

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDateTime, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MIN_OPACITY: f32 = 0.3;
pub const MAX_OPACITY: f32 = 1.0;
pub const OPACITY_STEP: f32 = 0.05;
pub const GHOST_MODE_OPACITY: f32 = 0.45;
pub const DEFAULT_FONT_SIZE: f32 = 14.0;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 28.0;
pub const FONT_SIZE_STEP: f32 = 1.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteTheme {
    pub id: String,
    pub name: String,
    pub bg_hex: String,
    pub header_hex: String,
    pub text_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: String,
    pub note_id: String,
    pub label: String,
    pub is_checked: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TextStyleRun {
    pub start: usize,
    pub end: usize,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strikethrough: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStyleFlags {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKind {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl TextStyleFlags {
    pub fn is_empty(self) -> bool {
        !self.bold && !self.italic && !self.underline && !self.strikethrough
    }

    pub fn get(self, kind: StyleKind) -> bool {
        match kind {
            StyleKind::Bold => self.bold,
            StyleKind::Italic => self.italic,
            StyleKind::Underline => self.underline,
            StyleKind::Strikethrough => self.strikethrough,
        }
    }

    pub fn set(&mut self, kind: StyleKind, value: bool) {
        match kind {
            StyleKind::Bold => self.bold = value,
            StyleKind::Italic => self.italic = value,
            StyleKind::Underline => self.underline = value,
            StyleKind::Strikethrough => self.strikethrough = value,
        }
    }

    pub fn toggle(&mut self, kind: StyleKind) {
        let next = !self.get(kind);
        self.set(kind, next);
    }

    fn merge_from(&mut self, other: Self) {
        self.bold |= other.bold;
        self.italic |= other.italic;
        self.underline |= other.underline;
        self.strikethrough |= other.strikethrough;
    }

    pub fn to_run(self, start: usize, end: usize) -> TextStyleRun {
        TextStyleRun {
            start,
            end,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
        }
    }
}

impl TextStyleRun {
    pub fn flags(&self) -> TextStyleFlags {
        TextStyleFlags {
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub theme_id: String,
    pub title: String,
    pub content: String,
    pub pos_x: f32,
    pub pos_y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    pub is_pinned: bool,
    pub is_collapsed: bool,
    pub is_visible: bool,
    #[serde(default)]
    pub is_click_through: bool,
    #[serde(default)]
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub checklist: Vec<ChecklistItem>,
    #[serde(default)]
    pub style_runs: Vec<TextStyleRun>,
    #[serde(default)]
    pub reminder_at: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default)]
    pub is_locked: bool,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub is_privacy_blur: bool,
    #[serde(default)]
    pub pinned_process: Option<String>,
}

const NOTE_HISTORY_LIMIT: usize = 30;

pub(crate) struct NoteSnapshot {
    title: String,
    content: String,
    style_runs: Vec<TextStyleRun>,
    checklist: Vec<ChecklistItem>,
}

impl NoteSnapshot {
    pub fn capture(note: &Note) -> Self {
        Self {
            title: note.title.clone(),
            content: note.content.clone(),
            style_runs: note.style_runs.clone(),
            checklist: note.checklist.clone(),
        }
    }

    fn matches(&self, note: &Note) -> bool {
        self.title == note.title
            && self.content == note.content
            && self.style_runs == note.style_runs
            && self.checklist == note.checklist
    }

    fn swap_with(&mut self, note: &mut Note) {
        std::mem::swap(&mut self.title, &mut note.title);
        std::mem::swap(&mut self.content, &mut note.content);
        std::mem::swap(&mut self.style_runs, &mut note.style_runs);
        std::mem::swap(&mut self.checklist, &mut note.checklist);
    }
}

#[derive(Default)]
pub(crate) struct NoteHistory {
    past: VecDeque<NoteSnapshot>,
    future: Vec<NoteSnapshot>,
}

impl NoteHistory {
    pub fn record(&mut self, before: NoteSnapshot, note: &Note) {
        if before.matches(note) {
            return;
        }
        if self.past.len() == NOTE_HISTORY_LIMIT {
            self.past.pop_front();
        }
        self.past.push_back(before);
        self.future.clear();
    }

    pub fn step(&mut self, note: &mut Note, redo: bool) -> bool {
        let snapshot = if redo {
            self.future.pop()
        } else {
            self.past.pop_back()
        };
        let Some(mut snapshot) = snapshot else {
            return false;
        };

        snapshot.swap_with(note);
        if redo {
            self.past.push_back(snapshot);
        } else {
            self.future.push(snapshot);
        }
        true
    }
}

#[cfg(test)]
#[test]
fn note_history_restores_styles_and_checklist_and_discards_redo_after_edit() {
    let mut note = Note::new("yellow", 0);
    let mut history = NoteHistory::default();
    let before = NoteSnapshot::capture(&note);
    note.content = "Kopi".into();
    note.style_runs = vec![TextStyleFlags { bold: true, ..Default::default() }.to_run(0, 4)];
    note.add_checklist_item("Beli kopi");
    history.record(before, &note);
    note.is_pinned = true;

    assert!(history.step(&mut note, false));
    assert!(note.content.is_empty() && note.style_runs.is_empty() && note.checklist.is_empty());
    assert!(note.is_pinned);
    assert!(history.step(&mut note, true));
    assert_eq!(note.content, "Kopi");
    assert!(note.style_runs[0].bold);
    assert_eq!(note.checklist[0].label, "Beli kopi");

    assert!(history.step(&mut note, false));
    let before = NoteSnapshot::capture(&note);
    note.title = "Judul baru".into();
    history.record(before, &note);
    assert!(!history.step(&mut note, true));

    for n in 0..=NOTE_HISTORY_LIMIT {
        let before = NoteSnapshot::capture(&note);
        note.title = n.to_string();
        history.record(before, &note);
    }
    for _ in 0..NOTE_HISTORY_LIMIT {
        assert!(history.step(&mut note, false));
    }
    assert_eq!(note.title, "0");
    assert!(!history.step(&mut note, false));
}

fn default_opacity() -> f32 {
    MAX_OPACITY
}

fn default_font_size() -> f32 {
    DEFAULT_FONT_SIZE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteTemplate {
    Blank,
    DailyTodo,
    MeetingNotes,
    ShoppingList,
    QuickReply,
}

impl NoteTemplate {
    pub fn all() -> &'static [NoteTemplate] {
        &[
            NoteTemplate::Blank,
            NoteTemplate::DailyTodo,
            NoteTemplate::MeetingNotes,
            NoteTemplate::ShoppingList,
            NoteTemplate::QuickReply,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            NoteTemplate::Blank => "Catatan Kosong",
            NoteTemplate::DailyTodo => "Daily To-Do",
            NoteTemplate::MeetingNotes => "Catatan Rapat",
            NoteTemplate::ShoppingList => "Daftar Belanja",
            NoteTemplate::QuickReply => "Template Balasan",
        }
    }
}

pub fn clamp_font_size(value: f32) -> f32 {
    if !value.is_finite() {
        return DEFAULT_FONT_SIZE;
    }
    value.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE).round()
}

pub fn step_font_size(current: f32, delta_y: f32) -> f32 {
    if delta_y > 0.0 {
        clamp_font_size(current + FONT_SIZE_STEP)
    } else if delta_y < 0.0 {
        clamp_font_size(current - FONT_SIZE_STEP)
    } else {
        clamp_font_size(current)
    }
}

pub fn count_words_and_chars(content: &str, checklist: &[ChecklistItem]) -> (usize, usize) {
    let mut words = content.split_whitespace().count();
    let mut chars = content.chars().count();
    for item in checklist {
        words += item.label.split_whitespace().count();
        chars += item.label.chars().count();
    }
    (words, chars)
}

pub fn format_note_for_clipboard(note: &Note) -> String {
    let body = note.content.trim_end();
    let mut checklist_lines = Vec::new();
    if !note.checklist.is_empty() {
        let mut items = note.checklist.clone();
        items.sort_by_key(|c| c.sort_order);
        for item in items {
            let mark = if item.is_checked { "x" } else { " " };
            checklist_lines.push(format!("- [{mark}] {}", item.label));
        }
    }

    if !body.is_empty() && !checklist_lines.is_empty() {
        format!("{body}\n\n{}", checklist_lines.join("\n"))
    } else if !body.is_empty() {
        body.to_owned()
    } else if !checklist_lines.is_empty() {
        checklist_lines.join("\n")
    } else {
        note.title.trim().to_owned()
    }
}

pub fn normalize_tag(raw: &str) -> Option<String> {
    let stripped = raw.trim().trim_start_matches('#');
    let collapsed = stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed.chars().take(24).collect())
    }
}

/// Normalizes an executable/process filter (e.g. `"C:\\Apps\\Code"` -> `Some("code.exe")`).
pub fn normalize_process_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let file_part = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if file_part.is_empty() {
        return None;
    }
    let lower = file_part.to_ascii_lowercase();
    if lower.contains('.') {
        Some(lower)
    } else {
        Some(format!("{lower}.exe"))
    }
}

pub fn reminder_in_minutes(minutes: i64) -> String {
    (Utc::now() + ChronoDuration::minutes(minutes)).to_rfc3339()
}

pub fn parse_local_reminder_input(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Isi waktu pengingat (mis. 14:30 atau 2026-12-20 09:00).".to_owned());
    }

    let local_now = Local::now();
    let naive_dt = if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M") {
        dt
    } else if let Ok(time) = NaiveTime::parse_from_str(trimmed, "%H:%M") {
        let mut candidate = local_now.date_naive().and_time(time);
        if candidate <= local_now.naive_local() {
            candidate += ChronoDuration::days(1);
        }
        candidate
    } else {
        return Err("Format waktu tidak valid. Gunakan HH:MM atau YYYY-MM-DD HH:MM.".to_owned());
    };

    let local_dt = Local
        .from_local_datetime(&naive_dt)
        .earliest()
        .ok_or_else(|| "Waktu lokal tidak valid.".to_owned())?;
    Ok(local_dt.with_timezone(&Utc).to_rfc3339())
}

pub fn format_reminder_local(rfc3339: &str) -> Option<String> {
    let dt = DateTime::parse_from_rfc3339(rfc3339).ok()?;
    let local_dt = dt.with_timezone(&Local);
    let today = Local::now().date_naive();
    if local_dt.date_naive() == today {
        Some(format!("Hari ini {}", local_dt.format("%H:%M")))
    } else {
        Some(local_dt.format("%d/%m %H:%M").to_string())
    }
}

pub fn is_reminder_due(rfc3339: &str, now_utc: DateTime<Utc>) -> bool {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| dt.with_timezone(&Utc) <= now_utc)
        .unwrap_or(false)
}

pub fn now_iso8601() -> String {
    Utc::now().to_rfc3339()
}

/// Clamps an opacity value into `0.3..=1.0`, falling back to `1.0` for non-finite values.
pub fn clamp_opacity(value: f32) -> f32 {
    if !value.is_finite() {
        return MAX_OPACITY;
    }
    let clamped = value.clamp(MIN_OPACITY, MAX_OPACITY);
    (clamped * 100.0).round() / 100.0
}

/// Adjusts opacity by `OPACITY_STEP` according to vertical mouse wheel scroll direction.
pub fn step_opacity(current: f32, scroll_delta_y: f32) -> f32 {
    if scroll_delta_y > 0.0 {
        clamp_opacity(current + OPACITY_STEP)
    } else if scroll_delta_y < 0.0 {
        clamp_opacity(current - OPACITY_STEP)
    } else {
        clamp_opacity(current)
    }
}

/// Normalizes `runs` within `0..=char_len`: splits overlaps, drops plain/empty runs,
/// sorts by `start`, and merges adjacent runs with identical flags.
pub fn normalize_style_runs(runs: &mut Vec<TextStyleRun>, char_len: usize) {
    let clamped: Vec<TextStyleRun> = runs
        .iter()
        .filter_map(|r| {
            let start = r.start.min(char_len);
            let end = r.end.min(char_len);
            let flags = r.flags();
            (start < end && !flags.is_empty()).then(|| flags.to_run(start, end))
        })
        .collect();

    if clamped.is_empty() {
        runs.clear();
        return;
    }

    let mut boundaries = Vec::with_capacity(clamped.len() * 2);
    for r in &clamped {
        boundaries.push(r.start);
        boundaries.push(r.end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut normalized: Vec<TextStyleRun> = Vec::new();
    for pair in boundaries.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a >= b {
            continue;
        }
        let mut combined = TextStyleFlags::default();
        for r in &clamped {
            if r.start <= a && b <= r.end {
                combined.merge_from(r.flags());
            }
        }
        if combined.is_empty() {
            continue;
        }
        if let Some(last) = normalized.last_mut()
            && last.end == a
            && last.flags() == combined
        {
            last.end = b;
        } else {
            normalized.push(combined.to_run(a, b));
        }
    }

    *runs = normalized;
}

/// Returns the style flags at `char_idx`, or default flags if unstyled.
pub fn style_at_char(runs: &[TextStyleRun], char_idx: usize) -> TextStyleFlags {
    let mut combined = TextStyleFlags::default();
    for r in runs {
        if r.start <= char_idx && char_idx < r.end {
            combined.merge_from(r.flags());
        }
    }
    combined
}

/// Returns `true` iff every character in `start..end` has `kind` active.
pub fn is_style_active_on_range(
    runs: &[TextStyleRun],
    start: usize,
    end: usize,
    kind: StyleKind,
) -> bool {
    if start >= end {
        return false;
    }

    let mut boundaries = vec![start, end];
    for r in runs {
        if r.end > start && r.start < end && r.flags().get(kind) {
            boundaries.push(r.start.max(start));
            boundaries.push(r.end.min(end));
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    boundaries.windows(2).all(|pair| {
        let (a, b) = (pair[0], pair[1]);
        runs.iter()
            .any(|r| r.start <= a && b <= r.end && r.flags().get(kind))
    })
}

/// Toggles `kind` across `start..end`, returning the resulting active state (`true` = applied).
pub fn toggle_style_on_range(
    runs: &mut Vec<TextStyleRun>,
    char_len: usize,
    start: usize,
    end: usize,
    kind: StyleKind,
) -> bool {
    let start = start.min(char_len);
    let end = end.min(char_len);
    if start >= end {
        return false;
    }

    let enable = !is_style_active_on_range(runs, start, end, kind);
    if enable {
        let mut flags = TextStyleFlags::default();
        flags.set(kind, true);
        runs.push(flags.to_run(start, end));
    } else {
        let mut split_runs = Vec::with_capacity(runs.len() + 2);
        for r in runs.drain(..) {
            if r.end <= start || r.start >= end {
                split_runs.push(r);
                continue;
            }
            if r.start < start {
                split_runs.push(r.flags().to_run(r.start, start));
            }
            let mid_start = r.start.max(start);
            let mid_end = r.end.min(end);
            if mid_start < mid_end {
                let mut mid_flags = r.flags();
                mid_flags.set(kind, false);
                if !mid_flags.is_empty() {
                    split_runs.push(mid_flags.to_run(mid_start, mid_end));
                }
            }
            if r.end > end {
                split_runs.push(r.flags().to_run(end, r.end));
            }
        }
        *runs = split_runs;
    }

    normalize_style_runs(runs, char_len);
    enable
}

/// Updates `runs` char offsets after an edit from `old_text` to `new_text`.
pub fn sync_style_runs_for_edit(
    runs: &mut Vec<TextStyleRun>,
    old_text: &str,
    new_text: &str,
    typing_style: TextStyleFlags,
) {
    let old_chars: Vec<char> = old_text.chars().collect();
    let new_chars: Vec<char> = new_text.chars().collect();

    let min_len = old_chars.len().min(new_chars.len());
    let mut prefix = 0;
    while prefix < min_len && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < (old_chars.len() - prefix)
        && suffix < (new_chars.len() - prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_end = old_chars.len() - suffix;
    let new_end = new_chars.len() - suffix;
    let deleted_len = old_end - prefix;
    let inserted_len = new_end - prefix;
    let delta = inserted_len as isize - deleted_len as isize;

    let mut updated = Vec::with_capacity(runs.len() + 2);
    for r in runs.drain(..) {
        if r.end <= prefix {
            updated.push(r);
        } else if r.start >= old_end {
            let new_start = (r.start as isize + delta).max(0) as usize;
            let new_r_end = (r.end as isize + delta).max(0) as usize;
            if new_start < new_r_end {
                updated.push(r.flags().to_run(new_start, new_r_end));
            }
        } else {
            if r.start < prefix {
                updated.push(r.flags().to_run(r.start, prefix));
            }
            if r.end > old_end {
                let tail_end = (r.end as isize + delta).max(0) as usize;
                if new_end < tail_end {
                    updated.push(r.flags().to_run(new_end, tail_end));
                }
            }
        }
    }

    if inserted_len > 0 && !typing_style.is_empty() {
        updated.push(typing_style.to_run(prefix, new_end));
    }

    *runs = updated;
    normalize_style_runs(runs, new_chars.len());
}

impl Note {
    /// Creates a new blank sticky note with cascaded initial coordinates.
    pub fn new(theme_id: impl Into<String>, cascade_index: usize) -> Self {
        let now = now_iso8601();
        let offset = (cascade_index % 6) as f32 * 28.0;
        Self {
            id: Uuid::new_v4().to_string(),
            theme_id: theme_id.into(),
            title: String::from("Catatan Baru"),
            content: String::new(),
            pos_x: 120.0 + offset,
            pos_y: 120.0 + offset,
            width: 300.0,
            height: 280.0,
            opacity: MAX_OPACITY,
            is_pinned: false,
            is_collapsed: false,
            is_visible: true,
            is_click_through: false,
            deleted_at: None,
            created_at: now.clone(),
            updated_at: now,
            checklist: Vec::new(),
            style_runs: Vec::new(),
            reminder_at: None,
            tags: Vec::new(),
            font_size: DEFAULT_FONT_SIZE,
            is_locked: false,
            is_archived: false,
            images: Vec::new(),
            is_privacy_blur: false,
            pinned_process: None,
        }
    }

    /// Creates a pre-populated note from a quick `NoteTemplate`.
    pub fn from_template(
        template: NoteTemplate,
        theme_id: impl Into<String>,
        cascade_index: usize,
    ) -> Self {
        let mut note = Self::new(theme_id, cascade_index);
        match template {
            NoteTemplate::Blank => {}
            NoteTemplate::DailyTodo => {
                note.title = String::from("Daily To-Do");
                note.content = String::from("Prioritas hari ini:");
                note.add_tag("harian");
                note.add_checklist_item("Cek email & pesan");
                note.add_checklist_item("Selesaikan tugas utama");
                note.add_checklist_item("Review progres sore");
            }
            NoteTemplate::MeetingNotes => {
                let today = Local::now().format("%Y-%m-%d");
                note.title = String::from("Catatan Rapat");
                note.content = format!(
                    "Tanggal: {today}\nPeserta:\n- \n\nAgenda:\n- \n\nKeputusan & Tindak Lanjut:\n- "
                );
                note.add_tag("rapat");
            }
            NoteTemplate::ShoppingList => {
                note.title = String::from("Daftar Belanja");
                note.add_tag("belanja");
                note.add_checklist_item("Beras / bahan pokok");
                note.add_checklist_item("Sayur & buah");
                note.add_checklist_item("Kebutuhan rumah");
            }
            NoteTemplate::QuickReply => {
                note.title = String::from("Template Balasan");
                note.content = String::from(
                    "Halo, terima kasih sudah menghubungi.\n\nSaya sedang memproses hal ini dan akan memberi kabar secepatnya.\n\nTerima kasih!",
                );
                note.add_tag("balasan");
            }
        }
        note
    }

    /// Creates the starter note shown on first launch when no `notes.json` exists.
    pub fn welcome(theme_id: impl Into<String>) -> Self {
        let mut note = Self::new(theme_id, 0);
        note.title = String::from("Tempelin");
        note.content = String::from(
            "Selamat datang di Tempelin!\n\n\
             - Geser catatan lewat bar atas.\n\
             - Scroll di header untuk atur transparansi.\n\
             - Klik ikon checklist untuk daftar tugas interaktif.",
        );
        note
    }

    /// Appends a checklist item linked to this note and updates `updated_at`.
    pub fn add_checklist_item(&mut self, label: impl Into<String>) -> &mut ChecklistItem {
        let sort_order = self.checklist.len() as i32;
        self.checklist.push(ChecklistItem {
            id: Uuid::new_v4().to_string(),
            note_id: self.id.clone(),
            label: label.into(),
            is_checked: false,
            sort_order,
        });
        self.touch();
        self.checklist.last_mut().expect("just pushed item")
    }

    /// Removes a checklist item by ID, normalizes `sort_order`, and touches `updated_at`.
    pub fn remove_checklist_item(&mut self, item_id: &str) -> bool {
        let before = self.checklist.len();
        self.checklist.retain(|item| item.id != item_id);
        if self.checklist.len() == before {
            return false;
        }
        for (idx, item) in self.checklist.iter_mut().enumerate() {
            item.sort_order = idx as i32;
        }
        self.touch();
        true
    }

    /// Toggles a checklist item's completion state by ID and touches `updated_at`.
    #[allow(dead_code)]
    pub fn toggle_checklist_item(&mut self, item_id: &str) -> bool {
        if let Some(item) = self.checklist.iter_mut().find(|item| item.id == item_id) {
            item.is_checked = !item.is_checked;
            self.touch();
            true
        } else {
            false
        }
    }

    /// Returns `true` if this note is active (neither in Trash nor Archived).
    pub fn is_active(&self) -> bool {
        !self.is_trashed() && !self.is_archived
    }

    /// Returns `true` if this note is currently in the Trash (soft-deleted).
    pub fn is_trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Moves this note to Trash and hides it from the desktop.
    pub fn move_to_trash(&mut self) {
        self.deleted_at = Some(now_iso8601());
        self.is_visible = false;
        self.is_click_through = false;
        self.is_archived = false;
        self.touch();
    }

    /// Restores this note from Trash without changing its current visibility.
    pub fn restore_from_trash(&mut self) {
        self.deleted_at = None;
        self.touch();
    }

    /// Moves this note to Archive and hides it from the desktop.
    pub fn archive(&mut self) {
        self.is_archived = true;
        self.is_visible = false;
        self.is_click_through = false;
        self.touch();
    }

    /// Restores this note from Archive without changing its visibility.
    pub fn unarchive(&mut self) {
        self.is_archived = false;
        self.touch();
    }

    /// Normalizes and appends a tag if not already present. Returns `true` if added.
    pub fn add_tag(&mut self, raw: &str) -> bool {
        let Some(tag) = normalize_tag(raw) else {
            return false;
        };
        if self.tags.iter().any(|existing| existing == &tag) {
            return false;
        }
        self.tags.push(tag);
        self.touch();
        true
    }

    /// Removes an exact tag match. Returns `true` if removed.
    pub fn remove_tag(&mut self, tag: &str) -> bool {
        let before = self.tags.len();
        self.tags.retain(|existing| existing != tag);
        if self.tags.len() != before {
            self.touch();
            true
        } else {
            false
        }
    }

    /// Attaches a relative image path (e.g. `"images/<uuid>.png"`) if not already present.
    pub fn add_image(&mut self, rel_path: String) {
        if !self.images.iter().any(|existing| existing == &rel_path) {
            self.images.push(rel_path);
            self.touch();
        }
    }

    /// Detaches a relative image path. Returns `true` if removed.
    pub fn remove_image(&mut self, rel_path: &str) -> bool {
        let before = self.images.len();
        self.images.retain(|existing| existing != rel_path);
        if self.images.len() != before {
            self.touch();
            true
        } else {
            false
        }
    }

    /// Sets or clears the target process name for contextual app-pinning.
    pub fn set_pinned_process(&mut self, raw: Option<&str>) {
        self.pinned_process = raw.and_then(normalize_process_name);
        self.touch();
    }

    /// Returns effective opacity, capping to `GHOST_MODE_OPACITY` while click-through is enabled.
    pub fn effective_opacity(&self) -> f32 {
        let base = clamp_opacity(self.opacity);
        if self.is_click_through {
            base.min(GHOST_MODE_OPACITY)
        } else {
            base
        }
    }

    /// Updates `updated_at` to the current UTC timestamp.
    pub fn touch(&mut self) {
        self.updated_at = now_iso8601();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_clamping_and_stepping_respect_bounds() {
        assert_eq!(clamp_opacity(f32::NAN), 1.0);
        assert_eq!(clamp_opacity(0.1), 0.3);
        assert_eq!(clamp_opacity(1.5), 1.0);
        assert_eq!(clamp_opacity(0.754), 0.75);

        assert_eq!(step_opacity(1.0, -10.0), 0.95);
        assert_eq!(step_opacity(0.3, -10.0), 0.3);
        assert_eq!(step_opacity(0.3, 10.0), 0.35);
        assert_eq!(step_opacity(1.0, 10.0), 1.0);
        assert_eq!(step_opacity(0.65, 0.0), 0.65);
    }

    #[test]
    fn checklist_crud_maintains_fk_and_sort_order() {
        let mut note = Note::new("yellow", 0);
        let first_id = note.add_checklist_item("Pertama").id.clone();
        let second_id = note.add_checklist_item("Kedua").id.clone();
        let third_id = note.add_checklist_item("Ketiga").id.clone();

        assert_eq!(note.checklist.len(), 3);
        assert!(note.checklist.iter().all(|c| c.note_id == note.id));
        assert_eq!(note.checklist[0].sort_order, 0);
        assert_eq!(note.checklist[1].sort_order, 1);
        assert_eq!(note.checklist[2].sort_order, 2);

        assert!(note.toggle_checklist_item(&second_id));
        assert!(note.checklist[1].is_checked);
        assert!(!note.toggle_checklist_item("missing"));

        assert!(note.remove_checklist_item(&first_id));
        assert_eq!(note.checklist.len(), 2);
        assert_eq!(note.checklist[0].id, second_id);
        assert_eq!(note.checklist[0].sort_order, 0);
        assert_eq!(note.checklist[1].id, third_id);
        assert_eq!(note.checklist[1].sort_order, 1);
        assert!(!note.remove_checklist_item("missing"));
    }

    #[test]
    fn legacy_note_json_deserializes_with_phase5_defaults() {
        let legacy_json = r#"{
            "id": "note-1",
            "theme_id": "yellow",
            "title": "Lama",
            "content": "Isi catatan",
            "pos_x": 100.0,
            "pos_y": 100.0,
            "width": 300.0,
            "height": 280.0,
            "is_pinned": false,
            "is_collapsed": false,
            "is_visible": true,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }"#;

        let note: Note = serde_json::from_str(legacy_json).expect("deserialize legacy Note");
        assert!(!note.is_click_through);
        assert!(note.deleted_at.is_none());
        assert!(!note.is_trashed());
        assert!(note.style_runs.is_empty());
        assert_eq!(note.opacity, 1.0);
        assert!(note.reminder_at.is_none());
        assert!(note.tags.is_empty());
        assert_eq!(note.font_size, DEFAULT_FONT_SIZE);
        assert!(!note.is_locked);
        assert!(!note.is_archived);
        assert!(note.is_active());
        assert!(note.images.is_empty());
        assert!(!note.is_privacy_blur);
        assert!(note.pinned_process.is_none());
    }

    #[test]
    fn toggle_style_on_range_splits_merges_and_untoggles() {
        let mut runs = Vec::new();
        let len = 11; // "Halo Dunia!"

        assert!(toggle_style_on_range(&mut runs, len, 0, 4, StyleKind::Bold));
        assert!(toggle_style_on_range(&mut runs, len, 2, 7, StyleKind::Italic));
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0], TextStyleFlags { bold: true, ..Default::default() }.to_run(0, 2));
        assert_eq!(
            runs[1],
            TextStyleFlags {
                bold: true,
                italic: true,
                ..Default::default()
            }
            .to_run(2, 4)
        );
        assert_eq!(runs[2], TextStyleFlags { italic: true, ..Default::default() }.to_run(4, 7));

        // Partial untoggle on italic removes italic only from 2..4
        assert!(is_style_active_on_range(&runs, 2, 4, StyleKind::Italic));
        assert!(!toggle_style_on_range(&mut runs, len, 2, 4, StyleKind::Italic));
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0], TextStyleFlags { bold: true, ..Default::default() }.to_run(0, 4));
        assert_eq!(runs[1], TextStyleFlags { italic: true, ..Default::default() }.to_run(4, 7));
    }

    #[test]
    fn sync_style_runs_for_edit_handles_insert_delete_and_utf8() {
        let mut runs = vec![TextStyleFlags {
            bold: true,
            ..Default::default()
        }
        .to_run(5, 10)];

        // Insert "😀 " (2 chars) at start before styled range
        let old = "Halo Dunia";
        let new = "😀 Halo Dunia";
        sync_style_runs_for_edit(&mut runs, old, new, TextStyleFlags::default());
        assert_eq!(runs[0].start, 7);
        assert_eq!(runs[0].end, 12);

        // Insert "XYZ" inside bold range with active bold typing style
        let old2 = "😀 Halo Dunia";
        let new2 = "😀 Halo DXYZunia";
        sync_style_runs_for_edit(
            &mut runs,
            old2,
            new2,
            TextStyleFlags {
                bold: true,
                ..Default::default()
            },
        );
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].start, 7);
        assert_eq!(runs[0].end, 15);

        // Delete 3 chars inside bold range
        sync_style_runs_for_edit(&mut runs, new2, old2, TextStyleFlags::default());
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].start, 7);
        assert_eq!(runs[0].end, 12);
    }

    #[test]
    fn trash_lifecycle_and_ghost_effective_opacity() {
        let mut note = Note::new("blue", 0);
        assert!(!note.is_trashed());
        assert_eq!(note.effective_opacity(), 1.0);

        note.is_click_through = true;
        assert_eq!(note.effective_opacity(), GHOST_MODE_OPACITY);

        note.opacity = 0.35;
        assert_eq!(note.effective_opacity(), 0.35);

        note.move_to_trash();
        assert!(note.is_trashed());
        assert!(!note.is_visible);
        assert!(!note.is_click_through);

        note.restore_from_trash();
        assert!(!note.is_trashed());
    }

    #[test]
    fn font_size_clamping_and_stepping_respect_bounds() {
        assert_eq!(clamp_font_size(f32::NAN), DEFAULT_FONT_SIZE);
        assert_eq!(clamp_font_size(6.0), MIN_FONT_SIZE);
        assert_eq!(clamp_font_size(40.0), MAX_FONT_SIZE);
        assert_eq!(clamp_font_size(15.4), 15.0);

        assert_eq!(step_font_size(14.0, 10.0), 15.0);
        assert_eq!(step_font_size(14.0, -10.0), 13.0);
        assert_eq!(step_font_size(MIN_FONT_SIZE, -10.0), MIN_FONT_SIZE);
        assert_eq!(step_font_size(MAX_FONT_SIZE, 10.0), MAX_FONT_SIZE);
    }

    #[test]
    fn word_and_character_counts_and_clipboard_formatting_work() {
        let mut note = Note::new("yellow", 0);
        note.title = String::from("Catatan Uji");
        note.content = String::from("Halo dunia Rust!");
        let first = note.add_checklist_item("Cek kode").id.clone();
        note.toggle_checklist_item(&first);

        assert_eq!(count_words_and_chars(&note.content, &note.checklist), (5, 24));
        assert_eq!(
            format_note_for_clipboard(&note),
            "Halo dunia Rust!\n\n- [x] Cek kode"
        );

        let empty = Note::new("blue", 1);
        assert_eq!(format_note_for_clipboard(&empty), "Catatan Baru");
    }

    #[test]
    fn tag_normalization_dedup_and_archive_lifecycle_work() {
        let mut note = Note::new("green", 0);
        assert!(note.is_active());
        assert!(!note.add_tag("   ###   "));
        assert!(note.add_tag(" #Kerja   Penting "));
        assert_eq!(note.tags, vec!["kerja penting"]);
        assert!(!note.add_tag("kerja penting"));
        assert!(note.remove_tag("kerja penting"));
        assert!(note.tags.is_empty());

        note.is_click_through = true;
        note.archive();
        assert!(note.is_archived);
        assert!(!note.is_active());
        assert!(!note.is_visible);
        assert!(!note.is_click_through);

        note.unarchive();
        assert!(!note.is_archived);
        assert!(note.is_active());
    }

    #[test]
    fn note_templates_populate_expected_fields() {
        for &tmpl in NoteTemplate::all() {
            let note = Note::from_template(tmpl, "yellow", 0);
            assert!(note.is_active());
            match tmpl {
                NoteTemplate::Blank => assert_eq!(note.title, "Catatan Baru"),
                NoteTemplate::DailyTodo => {
                    assert_eq!(note.title, "Daily To-Do");
                    assert_eq!(note.checklist.len(), 3);
                    assert_eq!(note.tags, vec!["harian"]);
                }
                NoteTemplate::MeetingNotes => {
                    assert_eq!(note.title, "Catatan Rapat");
                    assert!(note.content.contains("Agenda:"));
                    assert_eq!(note.tags, vec!["rapat"]);
                }
                NoteTemplate::ShoppingList => {
                    assert_eq!(note.title, "Daftar Belanja");
                    assert_eq!(note.checklist.len(), 3);
                    assert_eq!(note.tags, vec!["belanja"]);
                }
                NoteTemplate::QuickReply => {
                    assert_eq!(note.title, "Template Balasan");
                    assert!(note.content.contains("terima kasih"));
                    assert_eq!(note.tags, vec!["balasan"]);
                }
            }
        }
    }

    #[test]
    fn reminder_parsing_and_due_check_work() {
        assert!(parse_local_reminder_input("").is_err());
        assert!(parse_local_reminder_input("bukan-tanggal").is_err());

        let parsed_full = parse_local_reminder_input("2030-05-10 09:30").expect("valid full datetime");
        assert!(format_reminder_local(&parsed_full).is_some());
        assert!(!is_reminder_due(&parsed_full, Utc::now()));

        let parsed_time = parse_local_reminder_input("23:59").expect("valid HH:MM");
        assert!(format_reminder_local(&parsed_time).is_some());

        let past = (Utc::now() - ChronoDuration::minutes(2)).to_rfc3339();
        assert!(is_reminder_due(&past, Utc::now()));
        assert!(!is_reminder_due("invalid-ts", Utc::now()));
    }

    #[test]
    fn process_name_normalization_and_image_attachment_work() {
        assert_eq!(normalize_process_name("Code"), Some("code.exe".to_owned()));
        assert_eq!(
            normalize_process_name(r"C:\Program Files\Chrome.EXE "),
            Some("chrome.exe".to_owned())
        );
        assert_eq!(normalize_process_name("   "), None);

        let mut note = Note::new("yellow", 0);
        note.add_image("images/a.png".to_owned());
        note.add_image("images/a.png".to_owned());
        assert_eq!(note.images, vec!["images/a.png"]);
        assert!(note.remove_image("images/a.png"));
        assert!(!note.remove_image("images/a.png"));
        assert!(note.images.is_empty());

        note.set_pinned_process(Some("notepad"));
        assert_eq!(note.pinned_process.as_deref(), Some("notepad.exe"));
        note.set_pinned_process(None);
        assert!(note.pinned_process.is_none());
    }
}
