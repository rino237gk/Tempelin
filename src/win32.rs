use std::path::Path;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::models::clamp_opacity;

/// Extracts a raw Win32 `HWND` value as `isize` from any `HasWindowHandle` owner.
pub fn extract_hwnd<T: HasWindowHandle>(handle_owner: &T) -> Option<isize> {
    let window_handle = handle_owner.window_handle().ok()?;
    match window_handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Formats the executable path as a quoted command string for the Windows Run registry value.
pub fn format_autostart_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

pub const EDGE_SNAP_THRESHOLD_PX: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorWorkArea {
    pub work_area: WorkArea,
    pub is_primary: bool,
}

/// Ensures `(pos_x, pos_y)` is visible on at least one active monitor; rescues off-screen or
/// non-finite coordinates back onto the primary monitor's work area.
pub fn ensure_position_on_monitors(
    pos_x: f32,
    pos_y: f32,
    width: f32,
    height: f32,
    monitors: &[MonitorWorkArea],
    pixels_per_point: f32,
) -> (f32, f32) {
    let ppp = pixels_per_point.max(0.5);
    let safe_w = width.max(200.0);
    let safe_h = height.max(32.0);

    if monitors.is_empty() {
        return if pos_x.is_finite() && pos_y.is_finite() {
            (pos_x, pos_y)
        } else {
            (120.0, 120.0)
        };
    }

    let logical_monitors: Vec<(f32, f32, f32, f32, bool)> = monitors
        .iter()
        .map(|m| {
            (
                m.work_area.left as f32 / ppp,
                m.work_area.top as f32 / ppp,
                m.work_area.right as f32 / ppp,
                m.work_area.bottom as f32 / ppp,
                m.is_primary,
            )
        })
        .collect();

    if pos_x.is_finite() && pos_y.is_finite() {
        let header_bottom = pos_y + 36.0;
        let note_right = pos_x + safe_w;
        let visible_on_any = logical_monitors.iter().any(|&(left, top, right, bottom, _)| {
            let overlap_x = (note_right.min(right) - pos_x.max(left)).max(0.0);
            let overlap_y = (header_bottom.min(bottom) - pos_y.max(top)).max(0.0);
            overlap_x >= 60.0 && overlap_y >= 24.0
        });
        if visible_on_any {
            return (pos_x, pos_y);
        }
    }

    let &(left, top, right, bottom, _) = logical_monitors
        .iter()
        .find(|m| m.4)
        .unwrap_or(&logical_monitors[0]);
    let mon_w = (right - left).max(safe_w);
    let mon_h = (bottom - top).max(160.0);

    if !pos_x.is_finite() || !pos_y.is_finite() {
        return (left + 80.0, top + 80.0);
    }

    let max_x = (left + mon_w - safe_w).max(left);
    let max_y = (top + mon_h - safe_h.min(mon_h)).max(top);
    (pos_x.clamp(left, max_x), pos_y.clamp(top, max_y))
}

/// Computes a centered `(x, y)` position on the primary monitor (or fallback if none).
pub fn compute_primary_center(
    width: f32,
    height: f32,
    monitors: &[MonitorWorkArea],
    pixels_per_point: f32,
) -> (f32, f32) {
    let ppp = pixels_per_point.max(0.5);
    let Some(primary) = monitors.iter().find(|m| m.is_primary).or_else(|| monitors.first()) else {
        return (400.0, 260.0);
    };
    let left = primary.work_area.left as f32 / ppp;
    let top = primary.work_area.top as f32 / ppp;
    let right = primary.work_area.right as f32 / ppp;
    let bottom = primary.work_area.bottom as f32 / ppp;
    let x = left + ((right - left - width) * 0.5).max(0.0);
    let y = top + ((bottom - top - height) * 0.5).max(0.0);
    (x.round(), y.round())
}

/// Extracts the lowercase executable filename from a Windows full process path.
pub fn extract_process_name_from_path(full_path: &str) -> Option<String> {
    let trimmed = full_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed.rsplit(['\\', '/']).next()?.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_ascii_lowercase())
    }
}

/// Converts normalized opacity (`0.3..=1.0`) to a Win32 `LWA_ALPHA` byte (`77..=255`).
pub fn opacity_to_alpha_byte(opacity: f32) -> u8 {
    (clamp_opacity(opacity) * 255.0).round() as u8
}

/// Snaps a window position to monitor work-area edges when within `threshold` pixels.
#[allow(clippy::too_many_arguments)]
pub fn snap_position_to_work_area(
    pos_x: f32,
    pos_y: f32,
    width: f32,
    height: f32,
    work_left: f32,
    work_top: f32,
    work_right: f32,
    work_bottom: f32,
    threshold: f32,
) -> (f32, f32) {
    let mut snapped_x = pos_x;
    let mut snapped_y = pos_y;

    let right_snap = work_right - width;
    if (pos_x - work_left).abs() <= threshold {
        snapped_x = work_left;
    } else if (pos_x - right_snap).abs() <= threshold {
        snapped_x = right_snap;
    }

    let bottom_snap = work_bottom - height;
    if (pos_y - work_top).abs() <= threshold {
        snapped_y = work_top;
    } else if (pos_y - bottom_snap).abs() <= threshold {
        snapped_y = bottom_snap;
    }

    (snapped_x, snapped_y)
}

/// Escapes XML special characters for safe Toast Notification payloads.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

/// Builds a `ToastGeneric` Windows notification XML payload with escaped text.
pub fn build_toast_xml(title: &str, body: &str) -> String {
    let title_xml = escape_xml(title);
    let body_xml = escape_xml(body);
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{title_xml}</text><text>{body_xml}</text></binding></visual></toast>"
    )
}

#[cfg(target_os = "windows")]
mod imp {
    use core::ffi::c_void;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::Foundation::{
        BOOL, COLORREF, CloseHandle, ERROR_FILE_NOT_FOUND, HWND, LPARAM, RECT,
    };
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromWindow,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::Win32::System::Threading::{
        GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextW,
        GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA,
        SW_HIDE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    use windows::core::{HSTRING, PCWSTR, PWSTR, h};

    use super::{
        MonitorWorkArea, WorkArea, build_toast_xml, extract_process_name_from_path,
        format_autostart_command, opacity_to_alpha_byte,
    };

    const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const AUTOSTART_VALUE_NAME: &str = "Tempelin";

    #[inline]
    fn to_hwnd(hwnd_raw: isize) -> Option<HWND> {
        if hwnd_raw == 0 {
            None
        } else {
            Some(HWND(hwnd_raw as *mut c_void))
        }
    }

    fn encode_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(core::iter::once(0)).collect()
    }

    unsafe extern "system" fn enum_thread_wnd_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(hwnd).as_bool() } {
            apply_tool_window_style(hwnd.0 as isize);
        }
        BOOL(1)
    }

    pub fn apply_tool_window_style(hwnd_raw: isize) {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return;
        };

        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_style =
                (ex_style | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);

            if new_style != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND(core::ptr::null_mut()),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );

                // Briefly toggle visibility so Windows 11 Taskbar and Alt+Tab drop the entry immediately.
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
            }
        }
    }

    pub fn apply_tool_window_style_to_all_app_windows() {
        unsafe {
            let thread_id = GetCurrentThreadId();
            let _ = EnumThreadWindows(thread_id, Some(enum_thread_wnd_proc), LPARAM(0));
        }
    }

    pub fn set_always_on_top(hwnd_raw: isize, pinned: bool) {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return;
        };

        let insert_after = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn show_window(hwnd_raw: isize, visible: bool) {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return;
        };

        unsafe {
            let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
            if visible {
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    pub fn is_window_visible(hwnd_raw: isize) -> bool {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return false;
        };
        unsafe { IsWindowVisible(hwnd).as_bool() }
    }

    pub fn set_window_opacity(hwnd_raw: isize, opacity: f32) {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return;
        };

        let alpha = opacity_to_alpha_byte(opacity);
        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let is_layered = (ex_style & WS_EX_LAYERED.0 as isize) != 0;
            if alpha == 255 && !is_layered {
                return;
            }
            if !is_layered {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | WS_EX_LAYERED.0 as isize);
            }
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
    }

    struct TitleSearch<'a> {
        target: &'a str,
        found: Option<isize>,
    }

    unsafe extern "system" fn find_by_title_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = unsafe { &mut *(lparam.0 as *mut TitleSearch<'_>) };
        let mut buf = [0u16; 128];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if len > 0 && String::from_utf16_lossy(&buf[..len as usize]) == state.target {
            state.found = Some(hwnd.0 as isize);
            return BOOL(0);
        }
        BOOL(1)
    }

    pub fn find_window_by_title(target_title: &str) -> Option<isize> {
        let mut state = TitleSearch {
            target: target_title,
            found: None,
        };
        unsafe {
            let thread_id = GetCurrentThreadId();
            let ptr = (&mut state as *mut TitleSearch<'_>) as isize;
            let _ = EnumThreadWindows(thread_id, Some(find_by_title_proc), LPARAM(ptr));
        }
        state.found
    }

    pub fn get_monitor_work_area(hwnd_raw: isize) -> Option<WorkArea> {
        let hwnd = to_hwnd(hwnd_raw)?;
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: core::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                Some(WorkArea {
                    left: info.rcWork.left,
                    top: info.rcWork.top,
                    right: info.rcWork.right,
                    bottom: info.rcWork.bottom,
                })
            } else {
                None
            }
        }
    }

    pub fn set_click_through(hwnd_raw: isize, enabled: bool) {
        let Some(hwnd) = to_hwnd(hwnd_raw) else {
            return;
        };

        unsafe {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_style = if enabled {
                ex_style | WS_EX_TRANSPARENT.0 as isize | WS_EX_LAYERED.0 as isize
            } else {
                ex_style & !(WS_EX_TRANSPARENT.0 as isize)
            };

            if new_style != ex_style {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND(core::ptr::null_mut()),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn is_autostart_enabled() -> bool {
        let sub_key = encode_wide_null(RUN_KEY_PATH);
        let value_name = encode_wide_null(AUTOSTART_VALUE_NAME);
        let mut h_key = HKEY::default();

        unsafe {
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_key.as_ptr()),
                0,
                KEY_READ,
                &mut h_key,
            );
            if !status.is_ok() {
                return false;
            }

            let exists = RegQueryValueExW(
                h_key,
                PCWSTR(value_name.as_ptr()),
                None,
                None,
                None,
                None,
            )
            .is_ok();
            let _ = RegCloseKey(h_key);
            exists
        }
    }

    pub fn set_autostart(enabled: bool) -> Result<(), String> {
        let sub_key = encode_wide_null(RUN_KEY_PATH);
        let value_name = encode_wide_null(AUTOSTART_VALUE_NAME);
        let mut h_key = HKEY::default();

        unsafe {
            let open_status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_key.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut h_key,
            );
            if !open_status.is_ok() {
                return Err(format!(
                    "Failed to open Run registry key: {:?}",
                    open_status
                ));
            }

            let result = if enabled {
                match std::env::current_exe() {
                    Ok(exe_path) => {
                        let cmd_wide = encode_wide_null(&format_autostart_command(&exe_path));
                        let data_bytes = core::slice::from_raw_parts(
                            cmd_wide.as_ptr() as *const u8,
                            cmd_wide.len() * core::mem::size_of::<u16>(),
                        );
                        let status = RegSetValueExW(
                            h_key,
                            PCWSTR(value_name.as_ptr()),
                            0,
                            REG_SZ,
                            Some(data_bytes),
                        );
                        if status.is_ok() {
                            Ok(())
                        } else {
                            Err(format!("Failed to write Run registry value: {:?}", status))
                        }
                    }
                    Err(err) => Err(format!("Failed to resolve executable path: {err}")),
                }
            } else {
                let status = RegDeleteValueW(h_key, PCWSTR(value_name.as_ptr()));
                if status.is_ok() || status == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(format!("Failed to delete Run registry value: {:?}", status))
                }
            };

            let _ = RegCloseKey(h_key);
            result
        }
    }

    pub fn init_winrt_for_thread() {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
    }

    pub fn send_toast_notification(title: &str, body: &str) -> Result<(), String> {
        // Registered system PowerShell AppUserModelId allows native Toast notifications
        // without requiring a separate packaged MSIX identity or custom Start Menu shortcut.
        let app_id = h!(
            "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe"
        );
        let xml = XmlDocument::new().map_err(|e| format!("XmlDocument init failed: {e}"))?;
        let payload = HSTRING::from(build_toast_xml(title, body));
        xml.LoadXml(&payload)
            .map_err(|e| format!("XmlDocument LoadXml failed: {e}"))?;
        let toast = ToastNotification::CreateToastNotification(&xml)
            .map_err(|e| format!("CreateToastNotification failed: {e}"))?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(app_id)
            .map_err(|e| format!("CreateToastNotifierWithId failed: {e}"))?;
        notifier
            .Show(&toast)
            .map_err(|e| format!("Toast Show failed: {e}"))
    }

    unsafe extern "system" fn enum_monitors_proc(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<MonitorWorkArea>) };
        let mut info = MONITORINFO {
            cbSize: core::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() } {
            out.push(MonitorWorkArea {
                work_area: WorkArea {
                    left: info.rcWork.left,
                    top: info.rcWork.top,
                    right: info.rcWork.right,
                    bottom: info.rcWork.bottom,
                },
                is_primary: (info.dwFlags & 1) != 0,
            });
        }
        BOOL(1)
    }

    pub fn enumerate_monitor_work_areas() -> Vec<MonitorWorkArea> {
        let mut areas: Vec<MonitorWorkArea> = Vec::new();
        unsafe {
            let ptr = (&mut areas as *mut Vec<MonitorWorkArea>) as isize;
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_monitors_proc), LPARAM(ptr));
        }
        areas
    }

    pub fn get_foreground_process_name() -> Option<String> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return None;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let queried = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(handle);
            if queried.is_err() || len == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            extract_process_name_from_path(&path)
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn apply_tool_window_style(_hwnd_raw: isize) {}
    pub fn apply_tool_window_style_to_all_app_windows() {}
    pub fn set_always_on_top(_hwnd_raw: isize, _pinned: bool) {}
    pub fn show_window(_hwnd_raw: isize, _visible: bool) {}
    pub fn is_window_visible(_hwnd_raw: isize) -> bool {
        true
    }
    pub fn set_window_opacity(_hwnd_raw: isize, _opacity: f32) {}
    pub fn find_window_by_title(_target_title: &str) -> Option<isize> {
        None
    }
    pub fn get_monitor_work_area(_hwnd_raw: isize) -> Option<super::WorkArea> {
        None
    }
    pub fn set_click_through(_hwnd_raw: isize, _enabled: bool) {}
    pub fn is_autostart_enabled() -> bool {
        false
    }
    pub fn set_autostart(_enabled: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn init_winrt_for_thread() {}
    pub fn send_toast_notification(_title: &str, _body: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn enumerate_monitor_work_areas() -> Vec<super::MonitorWorkArea> {
        Vec::new()
    }
    pub fn get_foreground_process_name() -> Option<String> {
        None
    }
}

/// Applies `WS_EX_TOOLWINDOW` and strips `WS_EX_APPWINDOW` to hide the window from Taskbar and Alt+Tab.
pub fn apply_tool_window_style(hwnd_raw: isize) {
    imp::apply_tool_window_style(hwnd_raw);
}

/// Applies `WS_EX_TOOLWINDOW` to every visible window belonging to the current UI thread.
pub fn apply_tool_window_style_to_all_app_windows() {
    imp::apply_tool_window_style_to_all_app_windows();
}

/// Sets or clears Win32 `HWND_TOPMOST` on the specified window handle.
pub fn set_always_on_top(hwnd_raw: isize, pinned: bool) {
    imp::set_always_on_top(hwnd_raw, pinned);
}

/// Shows or hides a Win32 window handle directly.
pub fn show_window(hwnd_raw: isize, visible: bool) {
    imp::show_window(hwnd_raw, visible);
}

/// Returns whether the underlying Win32 window is currently visible.
pub fn is_window_visible(hwnd_raw: isize) -> bool {
    imp::is_window_visible(hwnd_raw)
}

/// Applies per-window alpha transparency via `WS_EX_LAYERED` + `SetLayeredWindowAttributes`.
pub fn set_window_opacity(hwnd_raw: isize, opacity: f32) {
    imp::set_window_opacity(hwnd_raw, opacity);
}

/// Finds a window belonging to the current UI thread by its exact Win32 title.
pub fn find_window_by_title(target_title: &str) -> Option<isize> {
    imp::find_window_by_title(target_title)
}

/// Returns the monitor work area (excluding taskbar) for the given window handle.
pub fn get_monitor_work_area(hwnd_raw: isize) -> Option<WorkArea> {
    imp::get_monitor_work_area(hwnd_raw)
}

/// Enables or disables Win32 `WS_EX_TRANSPARENT` click-through (Ghost Mode).
pub fn set_click_through(hwnd_raw: isize, enabled: bool) {
    imp::set_click_through(hwnd_raw, enabled);
}

/// Checks whether Tempelin is currently registered in `HKCU\...\Run`.
pub fn is_autostart_enabled() -> bool {
    imp::is_autostart_enabled()
}

/// Enables or disables registry autostart under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    imp::set_autostart(enabled)
}

/// Initializes multi-threaded WinRT apartment on the calling background thread.
pub fn init_winrt_for_thread() {
    imp::init_winrt_for_thread();
}

/// Dispatches a native Windows Toast Notification with title and body text.
pub fn send_toast_notification(title: &str, body: &str) -> Result<(), String> {
    imp::send_toast_notification(title, body)
}

/// Enumerates all active display monitors and their taskbar-free work areas.
pub fn enumerate_monitor_work_areas() -> Vec<MonitorWorkArea> {
    imp::enumerate_monitor_work_areas()
}

/// Returns the lowercase executable filename of the current foreground window (e.g. `"code.exe"`).
pub fn get_foreground_process_name() -> Option<String> {
    imp::get_foreground_process_name()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn format_autostart_command_quotes_executable_path() {
        let path = PathBuf::from(r"C:\Program Files\Tempelin\tempelin.exe");
        assert_eq!(
            format_autostart_command(&path),
            r#""C:\Program Files\Tempelin\tempelin.exe""#
        );
    }

    #[test]
    fn opacity_to_alpha_byte_maps_bounds_accurately() {
        assert_eq!(opacity_to_alpha_byte(1.0), 255);
        assert_eq!(opacity_to_alpha_byte(0.3), 77);
        assert_eq!(opacity_to_alpha_byte(0.5), 128);
        assert_eq!(opacity_to_alpha_byte(0.0), 77);
        assert_eq!(opacity_to_alpha_byte(2.0), 255);
    }

    #[test]
    fn snap_position_snaps_all_edges_within_threshold() {
        // Left & top edge snap
        assert_eq!(
            snap_position_to_work_area(10.0, 12.0, 300.0, 280.0, 0.0, 0.0, 1920.0, 1040.0, 15.0),
            (0.0, 0.0)
        );
        // Right & bottom edge snap
        assert_eq!(
            snap_position_to_work_area(
                1608.0, 750.0, 300.0, 280.0, 0.0, 0.0, 1920.0, 1040.0, 15.0
            ),
            (1620.0, 760.0)
        );
        // Outside threshold remains untouched
        assert_eq!(
            snap_position_to_work_area(40.0, 50.0, 300.0, 280.0, 0.0, 0.0, 1920.0, 1040.0, 15.0),
            (40.0, 50.0)
        );
    }

    #[test]
    fn escape_xml_and_build_toast_xml_escape_special_chars() {
        assert_eq!(
            escape_xml(r#"A & B <tag> "quote" 'apos'"#),
            "A &amp; B &lt;tag&gt; &quot;quote&quot; &apos;apos&apos;"
        );
        let xml = build_toast_xml("Tempelin <Test>", "Cek & Verifikasi");
        assert!(xml.contains("<text>Tempelin &lt;Test&gt;</text>"));
        assert!(xml.contains("<text>Cek &amp; Verifikasi</text>"));
    }

    #[test]
    fn ensure_position_on_monitors_keeps_visible_and_rescues_offscreen() {
        let monitors = vec![
            MonitorWorkArea {
                work_area: WorkArea {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                is_primary: true,
            },
            MonitorWorkArea {
                work_area: WorkArea {
                    left: 1920,
                    top: 0,
                    right: 3840,
                    bottom: 1040,
                },
                is_primary: false,
            },
        ];

        // Visible on primary stays unchanged
        assert_eq!(
            ensure_position_on_monitors(150.0, 120.0, 300.0, 280.0, &monitors, 1.0),
            (150.0, 120.0)
        );
        // Visible on secondary monitor stays unchanged
        assert_eq!(
            ensure_position_on_monitors(2100.0, 200.0, 300.0, 280.0, &monitors, 1.0),
            (2100.0, 200.0)
        );
        // Off-screen (disconnected 3rd monitor at x=4200) is pulled into primary monitor
        let rescued = ensure_position_on_monitors(4200.0, 120.0, 300.0, 280.0, &monitors, 1.0);
        assert!(rescued.0 >= 0.0 && rescued.0 <= 1620.0);
        assert_eq!(rescued.1, 120.0);

        // Non-finite coords are rescued safely
        assert_eq!(
            ensure_position_on_monitors(f32::NAN, 100.0, 300.0, 280.0, &monitors, 1.0),
            (80.0, 80.0)
        );
    }

    #[test]
    fn compute_primary_center_and_extract_process_name_work() {
        let monitors = vec![MonitorWorkArea {
            work_area: WorkArea {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            is_primary: true,
        }];
        assert_eq!(compute_primary_center(420.0, 96.0, &monitors, 1.0), (750.0, 472.0));
        assert_eq!(
            extract_process_name_from_path(r"C:\Program Files\Microsoft VS Code\Code.exe"),
            Some("code.exe".to_owned())
        );
        assert_eq!(extract_process_name_from_path(""), None);
    }
}
