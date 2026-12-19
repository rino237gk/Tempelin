pub mod note;
pub mod settings;

pub use note::{
    Note, NoteTemplate, NoteTheme, StyleKind, TextStyleFlags, TextStyleRun, clamp_font_size,
    clamp_opacity, count_words_and_chars, format_note_for_clipboard, format_reminder_local,
    is_reminder_due, is_style_active_on_range, now_iso8601, parse_local_reminder_input,
    reminder_in_minutes, step_font_size, step_opacity, style_at_char, sync_style_runs_for_edit,
    toggle_style_on_range,
};
pub use settings::AppSettings;

use serde::{Deserialize, Serialize};

use crate::ui::theme::default_themes;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoreData {
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub themes: Vec<NoteTheme>,
    #[serde(default)]
    pub notes: Vec<Note>,
}

impl StoreData {
    /// Creates initial application data with default themes, settings, and one welcome note.
    pub fn default_initial() -> Self {
        let settings = AppSettings::default();
        let welcome_note = Note::welcome(settings.default_theme_id.clone());
        Self {
            settings,
            themes: default_themes(),
            notes: vec![welcome_note],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::note::ChecklistItem;

    #[test]
    fn legacy_settings_load_without_backup_directory() {
        let mut legacy = serde_json::to_value(AppSettings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("backup_dir");
        let settings: AppSettings = serde_json::from_value(legacy).unwrap();
        assert!(settings.backup_dir.is_none());
    }

    #[test]
    fn store_data_json_roundtrip_matches_erd_fields() {
        let mut data = StoreData::default_initial();
        let note_id = data.notes[0].id.clone();
        data.notes[0].checklist.push(ChecklistItem {
            id: "item-1".to_owned(),
            note_id,
            label: "Beli kopi".to_owned(),
            is_checked: false,
            sort_order: 0,
        });

        let json = serde_json::to_string_pretty(&data).expect("serialize StoreData");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("parse Value");

        assert!(parsed.get("settings").is_some());
        assert!(parsed.get("themes").is_some());
        assert!(parsed.get("notes").is_some());
        assert_eq!(parsed["settings"]["id"], 1);
        assert_eq!(parsed["settings"]["default_theme_id"], "yellow");
        assert_eq!(parsed["notes"][0]["checklist"][0]["label"], "Beli kopi");

        let roundtrip: StoreData = serde_json::from_str(&json).expect("deserialize StoreData");
        assert_eq!(roundtrip, data);
    }
}
