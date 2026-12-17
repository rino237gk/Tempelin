use std::sync::Arc;
use std::sync::atomic::AtomicIsize;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::tray::wake_eframe_loop;

const DEFAULT_TOGGLE_HOTKEY: &str = "Ctrl+Shift+S";
const DEFAULT_NEW_NOTE_HOTKEY: &str = "Ctrl+Alt+N";
const DEFAULT_QUICK_CAPTURE_HOTKEY: &str = "Ctrl+Shift+Space";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyCommand {
    ToggleShowHideAll,
    NewNote,
    QuickCapture,
}

/// Registers global keyboard shortcuts and forwards press events to `TempelinApp`.
pub struct HotkeyController {
    _manager: GlobalHotKeyManager,
    rx: Receiver<HotkeyCommand>,
}

impl HotkeyController {
    /// Initializes global hotkeys on the main thread.
    pub fn new(
        toggle_spec: &str,
        new_note_spec: &str,
        quick_capture_spec: &str,
        egui_ctx: egui::Context,
        root_hwnd: Arc<AtomicIsize>,
    ) -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|e| format!("Failed to create GlobalHotKeyManager: {e}"))?;

        let toggle_hotkey = parse_hotkey(toggle_spec)
            .or_else(|_| parse_hotkey(DEFAULT_TOGGLE_HOTKEY))?;
        let new_note_hotkey = parse_hotkey(new_note_spec)
            .or_else(|_| parse_hotkey(DEFAULT_NEW_NOTE_HOTKEY))?;
        let quick_capture_hotkey = parse_hotkey(quick_capture_spec)
            .or_else(|_| parse_hotkey(DEFAULT_QUICK_CAPTURE_HOTKEY))?;

        let toggle_id = manager
            .register(toggle_hotkey)
            .is_ok()
            .then(|| toggle_hotkey.id());
        let new_note_id = manager
            .register(new_note_hotkey)
            .is_ok()
            .then(|| new_note_hotkey.id());
        let quick_capture_id = manager
            .register(quick_capture_hotkey)
            .is_ok()
            .then(|| quick_capture_hotkey.id());

        let (tx, rx) = mpsc::channel();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }

            let cmd = if toggle_id.is_some_and(|id| event.id == id) {
                Some(HotkeyCommand::ToggleShowHideAll)
            } else if new_note_id.is_some_and(|id| event.id == id) {
                Some(HotkeyCommand::NewNote)
            } else if quick_capture_id.is_some_and(|id| event.id == id) {
                Some(HotkeyCommand::QuickCapture)
            } else {
                None
            };

            if let Some(cmd) = cmd {
                let _ = tx.send(cmd);
                wake_eframe_loop(&egui_ctx, &root_hwnd);
            }
        }));

        Ok(Self {
            _manager: manager,
            rx,
        })
    }

    pub fn try_recv(&self) -> Option<HotkeyCommand> {
        self.rx.try_recv().ok()
    }
}

/// Parses a human-readable shortcut specification such as `"Ctrl+Shift+S"` into a `HotKey`.
pub fn parse_hotkey(spec: &str) -> Result<HotKey, String> {
    let mut mods = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw_part in spec.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }

        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" => mods |= Modifiers::ALT,
            "win" | "super" | "meta" | "cmd" => mods |= Modifiers::SUPER,
            _ => {
                if key_code.is_some() {
                    return Err(format!("Multiple keys specified in hotkey '{spec}'"));
                }
                key_code = Some(parse_key_code(&lower).ok_or_else(|| {
                    format!("Unsupported key '{part}' in hotkey '{spec}'")
                })?);
            }
        }
    }

    let code = key_code.ok_or_else(|| format!("Missing key code in hotkey '{spec}'"))?;
    let modifiers = (!mods.is_empty()).then_some(mods);
    Ok(HotKey::new(modifiers, code))
}

fn parse_key_code(lower: &str) -> Option<Code> {
    match lower {
        "a" | "keya" => Some(Code::KeyA),
        "b" | "keyb" => Some(Code::KeyB),
        "c" | "keyc" => Some(Code::KeyC),
        "d" | "keyd" => Some(Code::KeyD),
        "e" | "keye" => Some(Code::KeyE),
        "f" | "keyf" => Some(Code::KeyF),
        "g" | "keyg" => Some(Code::KeyG),
        "h" | "keyh" => Some(Code::KeyH),
        "i" | "keyi" => Some(Code::KeyI),
        "j" | "keyj" => Some(Code::KeyJ),
        "k" | "keyk" => Some(Code::KeyK),
        "l" | "keyl" => Some(Code::KeyL),
        "m" | "keym" => Some(Code::KeyM),
        "n" | "keyn" => Some(Code::KeyN),
        "o" | "keyo" => Some(Code::KeyO),
        "p" | "keyp" => Some(Code::KeyP),
        "q" | "keyq" => Some(Code::KeyQ),
        "r" | "keyr" => Some(Code::KeyR),
        "s" | "keys" => Some(Code::KeyS),
        "t" | "keyt" => Some(Code::KeyT),
        "u" | "keyu" => Some(Code::KeyU),
        "v" | "keyv" => Some(Code::KeyV),
        "w" | "keyw" => Some(Code::KeyW),
        "x" | "keyx" => Some(Code::KeyX),
        "y" | "keyy" => Some(Code::KeyY),
        "z" | "keyz" => Some(Code::KeyZ),
        "0" | "digit0" => Some(Code::Digit0),
        "1" | "digit1" => Some(Code::Digit1),
        "2" | "digit2" => Some(Code::Digit2),
        "3" | "digit3" => Some(Code::Digit3),
        "4" | "digit4" => Some(Code::Digit4),
        "5" | "digit5" => Some(Code::Digit5),
        "6" | "digit6" => Some(Code::Digit6),
        "7" | "digit7" => Some(Code::Digit7),
        "8" | "digit8" => Some(Code::Digit8),
        "9" | "digit9" => Some(Code::Digit9),
        "f1" => Some(Code::F1),
        "f2" => Some(Code::F2),
        "f3" => Some(Code::F3),
        "f4" => Some(Code::F4),
        "f5" => Some(Code::F5),
        "f6" => Some(Code::F6),
        "f7" => Some(Code::F7),
        "f8" => Some(Code::F8),
        "f9" => Some(Code::F9),
        "f10" => Some(Code::F10),
        "f11" => Some(Code::F11),
        "f12" => Some(Code::F12),
        "space" => Some(Code::Space),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hotkey_parses_default_shortcuts() {
        let toggle = parse_hotkey("Ctrl+Shift+S").expect("parse Ctrl+Shift+S");
        assert_eq!(
            toggle,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyS)
        );

        let new_note = parse_hotkey("Ctrl+Alt+N").expect("parse Ctrl+Alt+N");
        assert_eq!(
            new_note,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyN)
        );

        let quick_capture = parse_hotkey("Ctrl+Shift+Space").expect("parse Ctrl+Shift+Space");
        assert_eq!(
            quick_capture,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space)
        );
    }

    #[test]
    fn parse_hotkey_is_case_insensitive_and_ignores_spaces() {
        let hk = parse_hotkey("  ctrl + alt + f9 ").expect("parse spaced lowercase");
        assert_eq!(
            hk,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F9)
        );
    }

    #[test]
    fn parse_hotkey_rejects_invalid_specs() {
        assert!(parse_hotkey("Ctrl+Shift").is_err());
        assert!(parse_hotkey("Ctrl+UnknownKey").is_err());
        assert!(parse_hotkey("Ctrl+A+B").is_err());
    }
}
