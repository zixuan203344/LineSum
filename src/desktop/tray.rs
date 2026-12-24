//! Tray callbacks run on the window thread, including inside nested Win32
//! event loops. Defer notebook operations until the next eframe update.
use std::{cell::Cell, ptr};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::InvalidateRect,
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, GWL_EXSTYLE, GetCursorPos, GetWindowLongW,
            HMENU, IsIconic, IsWindowVisible, MF_CHECKED, MF_SEPARATOR, MF_STRING, PostMessageW,
            SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
            WM_CLOSE, WM_NULL, WS_EX_TOPMOST,
        },
    },
    core::w,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayAction {
    Show,
    Hide,
    TogglePin,
    Settings,
    QuickEntry,
    Quit,
}

thread_local! {
    static PENDING: Cell<Option<(HWND, TrayAction)>> = const { Cell::new(None) };
}

pub(super) fn take(hwnd: HWND) -> Option<TrayAction> {
    let (owner, action) = PENDING.get()?;
    if hwnd != owner {
        return None;
    }
    PENDING.set(None);
    Some(action)
}

pub(super) fn post(hwnd: HWND, action: TrayAction) {
    if matches!(PENDING.get(), Some((_, TrayAction::Quit))) {
        return;
    }
    PENDING.set(Some((hwnd, action)));
    // WM_CLOSE follows normal persistence, including the save failure dialog.
    unsafe {
        if action == TrayAction::Quit {
            if PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0 {
                PENDING.set(None);
            }
        } else {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }
}

const WINDOW: usize = 1;
const PIN: usize = 2;
const SETTINGS: usize = 3;
const QUIT: usize = 4;

fn selected(id: usize, visible: bool) -> Option<TrayAction> {
    match id {
        WINDOW if visible => Some(TrayAction::Hide),
        WINDOW => Some(TrayAction::Show),
        PIN => Some(TrayAction::TogglePin),
        SETTINGS => Some(TrayAction::Settings),
        QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

struct Popup(HMENU);

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

fn popup(visible: bool, pinned: bool) -> Option<Popup> {
    unsafe {
        let handle = CreatePopupMenu();
        if handle.is_null() {
            return None;
        }
        let popup = Popup(handle);
        let toggle = if visible {
            w!("隐藏到托盘")
        } else {
            w!("显示主窗口")
        };
        let checked = if pinned { MF_CHECKED } else { 0 };
        for (flags, id, text) in [
            (MF_STRING, WINDOW, toggle),
            (MF_STRING | checked, PIN, w!("窗口置顶")),
            (MF_STRING, SETTINGS, w!("设置…")),
            (MF_SEPARATOR, 0, ptr::null()),
            (MF_STRING, QUIT, w!("保存并退出")),
        ] {
            if AppendMenuW(handle, flags, id, text) == 0 {
                return None;
            }
        }
        Some(popup)
    }
}

pub(super) fn menu(hwnd: HWND) -> Option<TrayAction> {
    let mut at = POINT::default();
    unsafe {
        if GetCursorPos(&mut at) == 0 {
            return None;
        }
        let visible = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
        let pinned = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let popup = popup(visible, pinned)?;
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            popup.0,
            TPM_NONOTIFY | TPM_RETURNCMD | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            0,
            hwnd,
            ptr::null(),
        );
        // Let the shell dismiss the menu on outside clicks, including
        // repeated openings while the owner is hidden.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        selected(id as usize, visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuState, MF_BYCOMMAND,
    };

    #[test]
    fn native_menu_reflects_pin_and_visibility_and_cancel_is_inert() {
        for visible in [false, true] {
            for pinned in [false, true] {
                let menu = popup(visible, pinned).unwrap();
                unsafe {
                    assert_eq!(GetMenuItemCount(menu.0), 5);
                    let pin = GetMenuState(menu.0, PIN as u32, MF_BYCOMMAND);
                    assert_eq!(pin & MF_CHECKED != 0, pinned);
                }
            }
        }
        assert_eq!(selected(WINDOW, true), Some(TrayAction::Hide));
        assert_eq!(selected(WINDOW, false), Some(TrayAction::Show));
        assert_eq!(selected(PIN, true), Some(TrayAction::TogglePin));
        assert_eq!(selected(SETTINGS, false), Some(TrayAction::Settings));
        assert_eq!(selected(QUIT, false), Some(TrayAction::Quit));
        assert_eq!(selected(0, true), None);
    }
}
