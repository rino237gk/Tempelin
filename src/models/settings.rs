use serde::{Deserialize, Serialize};

use super::note::now_iso8601;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub id: u8,
    pub autostart: bool,
    pub toggle_hotkey: String,
    pub new_note_hotkey: String,
    #[serde(default = "default_quick_capture_hotkey")]
    pub quick_capture_hotkey: String,
    pub default_theme_id: String,
    #[serde(default = "default_true")]
    pub show_word_count: bool,
    #[serde(default)]
    pub backup_dir: Option<String>,
    pub updated_at: String,
}

fn default_true() -> bool {
    true
}

fn default_quick_capture_hotkey() -> String {
    String::from("Ctrl+Shift+Space")
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            id: 1,
            autostart: false,
            toggle_hotkey: String::from("Ctrl+Shift+S"),
            new_note_hotkey: String::from("Ctrl+Alt+N"),
            quick_capture_hotkey: default_quick_capture_hotkey(),
            default_theme_id: String::from("yellow"),
            show_word_count: true,
            backup_dir: None,
            updated_at: now_iso8601(),
        }
    }
}
