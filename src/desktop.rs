//! Optional native window controls. No thread, polling timer or process-wide
//! keyboard hook is needed: Windows delivers the hotkey to the main window.
use eframe::egui;
use serde::{Deserialize, Serialize};

// Queue the native state transition before the rest of the frame, not after
// swap_buffers. Normal WM_SIZE handling, including tray mode, still applies.
pub(crate) fn window_command(
    ctx: &egui::Context,
    _frame: &eframe::Frame,
    command: egui::ViewportCommand,
) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, ShowWindow, ShowWindowAsync,
        };
        if let Ok(RawWindowHandle::Win32(window)) = _frame.window_handle().map(|h| h.as_raw()) {
            let hwnd = window.hwnd.get() as windows_sys::Win32::Foundation::HWND;
            let operation = match command {
                egui::ViewportCommand::Minimized(true) => Some(SW_MINIMIZE),
                egui::ViewportCommand::Maximized(true) => Some(SW_MAXIMIZE),
                egui::ViewportCommand::Maximized(false) => Some(SW_RESTORE),
                egui::ViewportCommand::Visible(false) => {
                    // Hide for the tray or after eframe confirms a close.
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    return;
                }
                _ => None,
            };
            if let Some(op) = operation
                && unsafe { ShowWindowAsync(hwnd, op) } != 0
            {
                ctx.request_repaint();
                return;
            }
        }
    }
    ctx.send_viewport_cmd(command);
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopSettings {
    pub(crate) edge: bool,
    pub(crate) tray: bool,
    hotkey: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    key: u16,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            edge: false,
            tray: false,
            hotkey: false,
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: 0x77, // VK_F8
        }
    }
}

impl DesktopSettings {
    pub(crate) fn active_hotkey(&self) -> Option<String> {
        #[cfg(windows)]
        if self.hotkey {
            return Some(self.key_label());
        }
        None
    }
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct Desktop {}

#[cfg(not(windows))]
impl Desktop {
    pub fn update(&mut self, _: &eframe::Frame, _: &DesktopSettings, _: u16) -> Result<(), String> {
        Ok(())
    }

    pub fn hotkey_ui(&mut self, ui: &mut egui::Ui, _: &mut DesktopSettings) {
        crate::syntax::settings_group(ui, "系统集成", |ui| {
            ui.weak("全局快捷键与最小化到托盘仅在 Windows 上可用。");
        });
    }
}

#[cfg(windows)]
pub use windows::Desktop;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
pub(crate) use tray::TrayAction;

#[cfg(windows)]
mod windows {
    use std::{num::NonZeroIsize, ptr, sync::OnceLock};

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::Gdi::{
                CreateRectRgnIndirect, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTONULL,
                MONITORINFO, MonitorFromWindow, SetWindowRgn,
            },
            UI::{
                Controls::WM_MOUSELEAVE,
                Input::KeyboardAndMouse::{
                    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
                    UnregisterHotKey, VK_0, VK_9, VK_A, VK_C, VK_F1, VK_F4, VK_F24, VK_NUMPAD0,
                    VK_NUMPAD9, VK_SPACE, VK_V, VK_X, VK_Y, VK_Z,
                },
                Shell::{
                    DefSubclassProc, GetWindowSubclass, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
                    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, RemoveWindowSubclass,
                    SetWindowSubclass, Shell_NotifyIconW,
                },
                WindowsAndMessaging::{
                    GWL_STYLE, GetForegroundWindow, GetWindowRect, HICON, ICON_BIG, ICON_SMALL,
                    IDI_APPLICATION, IsIconic, IsWindowVisible, IsZoomed, LoadIconW, PostMessageW,
                    RegisterWindowMessageW, SIZE_MINIMIZED, STYLESTRUCT, SW_HIDE, SW_MINIMIZE,
                    SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageW,
                    SetForegroundWindow, ShowWindow, WA_INACTIVE, WINDOWPOS, WM_ACTIVATE, WM_APP,
                    WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_ENTERSIZEMOVE, WM_GETICON, WM_HOTKEY,
                    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCMOUSEMOVE, WM_RBUTTONUP,
                    WM_SIZE, WM_STYLECHANGING, WM_WINDOWPOSCHANGING, WS_VISIBLE,
                },
            },
        },
        core::w,
    };

    use super::{DesktopSettings, TrayAction, egui, tray};

    const ID: usize = 0x4fac;
    const TRAY_CLICK: u32 = WM_APP + 0x4fa;
    const HIDE_MINIMIZED: u32 = TRAY_CLICK + 1;
    const HIDE_ON_LAUNCH: u32 = TRAY_CLICK + 2;
    // Only integers are passed to the subclass, never a pointer to App state.
    const TRAY: usize = 1;
    const HOTKEY: usize = 2;
    const EDGE: usize = 4;
    const CLIPPED: usize = 8;
    const START_HIDDEN: usize = 16;
    // Icon lifetime is independent of where minimized windows should go.
    const MINIMIZE_TO_TRAY: usize = 32;
    const ATTACHED: usize = 64;
    // Store the physical shadow width alongside the subclass flags.
    const INSET_SHIFT: usize = 8;

    #[derive(Default)]
    pub struct Desktop {
        window: Option<NonZeroIsize>,
        start_hidden: bool,
        attempted: Option<DesktopSettings>,
        inset: u16,
        error: Option<String>,
    }

    fn keys() -> impl Iterator<Item = u16> {
        (VK_F1..=VK_F24)
            .chain(VK_A..=VK_Z)
            .chain(VK_0..=VK_9)
            .chain(VK_NUMPAD0..=VK_NUMPAD9)
            .chain([VK_SPACE])
    }

    fn key_name(key: u16) -> String {
        match key {
            VK_F1..=VK_F24 => format!("F{}", key - VK_F1 + 1),
            VK_A..=VK_Z | VK_0..=VK_9 => char::from(key as u8).to_string(),
            VK_NUMPAD0..=VK_NUMPAD9 => format!("数字键盘 {}", key - VK_NUMPAD0),
            VK_SPACE => "空格".into(),
            _ => "请选择".into(),
        }
    }

    impl DesktopSettings {
        pub(super) fn key_label(&self) -> String {
            let mut label = String::new();
            for (enabled, name) in [
                (self.ctrl, "Ctrl+"),
                (self.alt, "Alt+"),
                (self.shift, "Shift+"),
                (self.win, "Win+"),
            ] {
                if enabled {
                    label.push_str(name);
                }
            }
            label.push_str(&key_name(self.key));
            label
        }

        fn modifiers(&self) -> Result<u32, &'static str> {
            if !keys().any(|k| k == self.key) {
                return Err("请重新选择快捷键。");
            }
            if !(self.ctrl || self.alt || self.win || (VK_F1..=VK_F24).contains(&self.key)) {
                return Err("非功能键请搭配 Ctrl、Alt 或 Win，避免影响正常打字。");
            }
            // RegisterHotKey takes precedence even when another app has focus.
            // Never capture basic editing keys, even if rebound in LineSum.
            if (self.alt && self.key == VK_F4)
                || (self.ctrl
                    && !self.alt
                    && !self.win
                    && (self.key == VK_V
                        || !self.shift && matches!(self.key, VK_A | VK_C | VK_X | VK_Y | VK_Z)))
            {
                return Err("该组合为系统编辑或关闭快捷键，请选择其他全局热键。");
            }
            let mut modifiers = MOD_NOREPEAT;
            for (enabled, mask) in [
                (self.ctrl, MOD_CONTROL),
                (self.alt, MOD_ALT),
                (self.shift, MOD_SHIFT),
                (self.win, MOD_WIN),
            ] {
                if enabled {
                    modifiers |= mask;
                }
            }
            Ok(modifiers)
        }
    }

    impl Desktop {
        // The borderless viewport's logical origin is not necessarily on
        // the primary display (a monitor can have a negative x coordinate).
        pub(crate) fn work_area_x(&self, scale: f32) -> Option<(f32, f32)> {
            let hwnd = self.window?.get() as HWND;
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: the live root HWND is used only to query its monitor;
            // the OS writes into this caller-owned MONITORINFO.
            unsafe {
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
                if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
                    return None;
                }
            }
            Some((
                info.rcWork.left as f32 / scale,
                info.rcWork.right as f32 / scale,
            ))
        }

        pub(crate) fn take_tray_action(&self) -> Option<TrayAction> {
            tray::take(self.window?.get() as HWND)
        }

        // Called only at creation. Changing the preference must never hide
        // the window the user is currently interacting with.
        pub(crate) fn request_silent_start(&mut self) {
            self.start_hidden = true;
        }

        pub fn hotkey_ui(&mut self, ui: &mut egui::Ui, settings: &mut DesktopSettings) {
            use crate::syntax::settings_group;
            settings_group(ui, "全局热键", |ui| {
                ui.horizontal_wrapped(|ui| {
                    let label = format!("启用 {} 快捷唤起", settings.key_label());
                    ui.checkbox(&mut settings.hotkey, label);
                    ui.weak("按一次聚焦末尾空行，再按收起窗口。");
                });
                if settings.hotkey {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut settings.ctrl, "Ctrl");
                        ui.checkbox(&mut settings.alt, "Alt");
                        ui.checkbox(&mut settings.shift, "Shift");
                        ui.checkbox(&mut settings.win, "Win");
                        egui::ComboBox::from_id_salt("hotkey")
                            .width(86.0)
                            .selected_text(key_name(settings.key))
                            .show_ui(ui, |ui| {
                                for key in keys() {
                                    ui.selectable_value(&mut settings.key, key, key_name(key));
                                }
                            });
                    });
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
                if ui.small_button("重试注册").clicked() {
                    self.attempted = None;
                    ui.ctx().request_repaint();
                }
            }
        }

        pub fn update(
            &mut self,
            frame: &eframe::Frame,
            settings: &DesktopSettings,
            inset: u16,
        ) -> Result<(), String> {
            let handle = match frame.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(window)) => Some(window.hwnd),
                _ => None,
            };
            if handle == self.window && self.attempted.as_ref() == Some(settings) {
                // Changing only shadow size or DPI must not re-register hotkeys.
                if settings.edge
                    && self.inset != inset
                    && let Some(id) = handle
                {
                    let hwnd = id.get() as HWND;
                    let flags = registered(hwnd);
                    if flags & EDGE != 0 {
                        let data = (flags & 0xff) | (usize::from(inset) << INSET_SHIFT);
                        unsafe {
                            SetWindowSubclass(hwnd, Some(window_proc), ID, data);
                        }
                    }
                    self.inset = inset;
                }
                return Ok(());
            }
            if handle != self.window {
                self.detach();
                self.window = handle;
            }
            self.attempted = Some(*settings);
            self.inset = inset;
            let start_hidden = std::mem::take(&mut self.start_hidden);
            let result = match handle {
                Some(id) => configure(id.get() as HWND, settings, inset, start_hidden),
                None if start_hidden || settings.hotkey || settings.tray || settings.edge => {
                    Err("暂未获得窗口句柄。".into())
                }
                None => Ok(()),
            };
            self.error = result.as_ref().err().cloned();
            result
        }

        fn detach(&mut self) {
            if let Some(id) = self.window.take() {
                let hwnd = id.get() as HWND;
                let flags = registered(hwnd);
                if flags != 0 {
                    remove(hwnd, flags);
                }
            }
        }
    }

    impl Drop for Desktop {
        fn drop(&mut self) {
            self.detach();
        }
    }

    fn registered(hwnd: HWND) -> usize {
        let mut flags = 0;
        // Confirm the subclass still exists: WM_NCDESTROY may precede App::drop.
        unsafe { GetWindowSubclass(hwnd, Some(window_proc), ID, &mut flags) };
        flags
    }

    fn configure(
        hwnd: HWND,
        settings: &DesktopSettings,
        inset: u16,
        start_hidden: bool,
    ) -> Result<(), String> {
        let mut flags = registered(hwnd);
        let mut errors = Vec::new();
        // Called only by eframe on the window's owning UI thread.
        unsafe {
            if flags & CLIPPED != 0 {
                expand(hwnd, flags);
            }
            flags &= TRAY | HOTKEY | START_HIDDEN;
            flags |= ATTACHED;
            if settings.tray {
                flags |= MINIMIZE_TO_TRAY;
            }
            if settings.edge {
                flags |= EDGE | (usize::from(inset) << INSET_SHIFT);
            }
            if flags & HOTKEY != 0 {
                UnregisterHotKey(hwnd, ID as i32);
                flags &= !HOTKEY;
            }
            if settings.hotkey {
                match settings.modifiers() {
                    Err(message) => errors.push(message),
                    Ok(mods) if RegisterHotKey(hwnd, ID as i32, mods, settings.key.into()) != 0 => {
                        flags |= HOTKEY;
                    }
                    _ => errors.push("全局快捷键已被占用或由系统保留，请更换组合。"),
                }
            }
            if flags & TRAY == 0 {
                if add_icon(hwnd) {
                    flags |= TRAY;
                } else {
                    errors.push("托盘图标创建失败，仍可从任务栏恢复。");
                }
            }
            // Never suppress startup without a working restore path.
            if start_hidden && flags & TRAY != 0 {
                flags |= START_HIDDEN;
            }
            if SetWindowSubclass(hwnd, Some(window_proc), ID, flags) == 0 {
                remove(hwnd, flags);
                errors.push("窗口消息注册失败。");
            } else {
                if !crate::instance::attach(hwnd) {
                    errors.push("注册单实例唤起窗口失败。");
                }
                if flags & START_HIDDEN != 0 {
                    // A prior restore cancels this message.
                    PostMessageW(hwnd, HIDE_ON_LAUNCH, 0, 0);
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join(" "))
        }
    }

    fn remove(hwnd: HWND, flags: usize) {
        // Only release registrations owned by this window and this subclass.
        crate::instance::detach(hwnd);
        tray::take(hwnd);
        unsafe {
            RemoveWindowSubclass(hwnd, Some(window_proc), ID);
            if flags & CLIPPED != 0 {
                SetWindowRgn(hwnd, ptr::null_mut(), 1);
            }
            if flags & HOTKEY != 0 {
                UnregisterHotKey(hwnd, ID as i32);
            }
            if flags & TRAY != 0 {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
            }
        }
    }

    fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ID as u32,
            ..Default::default()
        }
    }

    fn add_icon(hwnd: HWND) -> bool {
        let mut tip = [0; 128];
        for (dst, ch) in tip.iter_mut().zip(
            concat!(env!("APP_ZH"), " · LineSum  |  单击显示窗口，右键打开菜单").encode_utf16(),
        ) {
            *dst = ch;
        }
        // WM_GETICON and LoadIconW both return borrowed handles.
        unsafe {
            let mut icon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as HICON;
            if icon.is_null() {
                icon = SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0) as HICON;
            }
            if icon.is_null() {
                icon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
            }
            let data = NOTIFYICONDATAW {
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: TRAY_CLICK,
                hIcon: icon,
                szTip: tip,
                ..icon_data(hwnd)
            };
            // Explorer may also broadcast TaskbarCreated on a DPI change,
            // while the original icon still exists.
            Shell_NotifyIconW(NIM_ADD, &data) != 0 || Shell_NotifyIconW(NIM_MODIFY, &data) != 0
        }
    }

    fn restore(hwnd: HWND) {
        unsafe {
            let flags = registered(hwnd);
            if flags & START_HIDDEN != 0
                && SetWindowSubclass(hwnd, Some(window_proc), ID, flags & !START_HIDDEN) == 0
            {
                // Prefer a visible window even if Windows drops our hook.
                remove(hwnd, flags);
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else if IsWindowVisible(hwnd) == 0 {
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }

    // Clip to a narrow strip instead of moving the window off-screen. The
    // normal placement saved by eframe remains correct even while collapsed.
    fn strip(window: RECT, work: RECT, inset: i32) -> Option<RECT> {
        const EDGE_PX: i32 = 6;
        let width = EDGE_PX + inset;
        let w = window.right - window.left;
        let h = window.bottom - window.top;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        if w <= width || h <= width {
            return None;
        }
        // The outer window or the painted edge may be docked to the monitor.
        let near = |d| (-inset..=EDGE_PX).contains(&d);
        if near(window.left - work.left) {
            rect.right = width;
        } else if near(work.right - window.right) {
            rect.left = w - width;
        } else if near(window.top - work.top) {
            rect.bottom = width;
        } else if near(work.bottom - window.bottom) {
            rect.top = h - width;
        } else {
            return None;
        }
        Some(rect)
    }

    fn collapse(hwnd: HWND, flags: usize) {
        // Only run on focus/leave events, and use this monitor's work area.
        unsafe {
            if flags & CLIPPED != 0
                || IsIconic(hwnd) != 0
                || IsZoomed(hwnd) != 0
                || IsWindowVisible(hwnd) == 0
            {
                return;
            }
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let mut window = RECT::default();
            if monitor.is_null()
                || GetMonitorInfoW(monitor, &mut info) == 0
                || GetWindowRect(hwnd, &mut window) == 0
            {
                return;
            }
            let Some(rect) = strip(window, info.rcWork, (flags >> INSET_SHIFT) as i32) else {
                return;
            };
            let region = CreateRectRgnIndirect(&rect);
            if region.is_null() {
                return;
            }
            // Windows assumes ownership of the region only on success.
            if SetWindowRgn(hwnd, region, 1) == 0 {
                DeleteObject(region);
            } else if SetWindowSubclass(hwnd, Some(window_proc), ID, flags | CLIPPED) == 0 {
                SetWindowRgn(hwnd, ptr::null_mut(), 1);
            }
        }
    }

    fn expand(hwnd: HWND, flags: usize) {
        if flags & CLIPPED == 0 {
            return;
        }
        unsafe {
            SetWindowSubclass(hwnd, Some(window_proc), ID, flags & !CLIPPED);
            SetWindowRgn(hwnd, ptr::null_mut(), 1);
        }
    }

    // eframe starts the root HWND hidden but unconditionally shows it after
    // the first render. winit applies the visibility twice, via ShowWindow
    // and GWL_STYLE. Keep both hidden until the first explicit restore.
    unsafe fn suppress_initial_show(message: u32, wparam: WPARAM, lparam: LPARAM) {
        // Windows supplies writable message-specific records for these two
        // synchronous notifications, valid only until the callback returns.
        unsafe {
            match message {
                WM_WINDOWPOSCHANGING if lparam != 0 => {
                    let pos = &mut *(lparam as *mut WINDOWPOS);
                    if pos.flags & SWP_SHOWWINDOW != 0 {
                        pos.flags = (pos.flags & !SWP_SHOWWINDOW) | SWP_NOACTIVATE;
                    }
                }
                WM_STYLECHANGING if wparam as i32 == GWL_STYLE && lparam != 0 => {
                    (*(lparam as *mut STYLESTRUCT)).styleNew &= !WS_VISIBLE;
                }
                _ => {}
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        flags: usize,
    ) -> LRESULT {
        static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
        // Windows invokes this callback on the same main window thread.
        unsafe {
            if flags & START_HIDDEN != 0 {
                suppress_initial_show(message, wparam, lparam);
                if message == HIDE_ON_LAUNCH {
                    if IsWindowVisible(hwnd) != 0 {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    return 0;
                }
            }
            if flags & EDGE != 0 {
                match message {
                    WM_ACTIVATE if wparam as u32 & 0xffff == WA_INACTIVE => collapse(hwnd, flags),
                    WM_MOUSELEAVE if GetForegroundWindow() != hwnd => collapse(hwnd, flags),
                    WM_MOUSEMOVE
                    | WM_NCMOUSEMOVE
                    | WM_ACTIVATE
                    | WM_ENTERSIZEMOVE
                    | WM_SIZE
                    | WM_DISPLAYCHANGE
                    | WM_HOTKEY
                    | crate::instance::ACTIVATE => expand(hwnd, flags),
                    TRAY_CLICK if lparam as u32 == WM_LBUTTONUP => expand(hwnd, flags),
                    _ => {}
                }
            }
            match message {
                crate::instance::ACTIVATE => {
                    // A second launch is not a hotkey toggle. Preserve the
                    // document and selection even if we are already active.
                    restore(hwnd);
                    return 0;
                }
                WM_HOTKEY if wparam == ID && flags & HOTKEY != 0 => {
                    if GetForegroundWindow() == hwnd
                        && IsIconic(hwnd) == 0
                        && IsWindowVisible(hwnd) != 0
                    {
                        ShowWindow(hwnd, SW_MINIMIZE);
                    } else {
                        restore(hwnd);
                        tray::post(hwnd, TrayAction::QuickEntry);
                    }
                    return 0;
                }
                TRAY_CLICK if flags & TRAY != 0 && wparam == ID => {
                    match lparam as u32 {
                        WM_LBUTTONUP => restore(hwnd),
                        WM_RBUTTONUP | WM_CONTEXTMENU => {
                            if let Some(action) = tray::menu(hwnd) {
                                match action {
                                    TrayAction::Show => restore(hwnd),
                                    TrayAction::Hide => tray::post(hwnd, action),
                                    TrayAction::Quit => {
                                        // A save error may need to reopen a silent window.
                                        let current = registered(hwnd);
                                        if current & START_HIDDEN != 0 {
                                            SetWindowSubclass(
                                                hwnd,
                                                Some(window_proc),
                                                ID,
                                                current & !START_HIDDEN,
                                            );
                                        }
                                        tray::post(hwnd, action);
                                    }
                                    _ => {
                                        restore(hwnd);
                                        tray::post(hwnd, action);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    return 0;
                }
                WM_SIZE if hide_on_minimize(flags) && wparam as u32 == SIZE_MINIMIZED => {
                    // Let winit finish handling WM_SIZE before hiding the iconified window.
                    PostMessageW(hwnd, HIDE_MINIMIZED, 0, 0);
                }
                HIDE_MINIMIZED if hide_on_minimize(flags) && IsIconic(hwnd) != 0 => {
                    ShowWindow(hwnd, SW_HIDE);
                    return 0;
                }
                WM_NCDESTROY => remove(hwnd, flags),
                _ if message >= 0xc000
                    && message
                        == *TASKBAR_CREATED
                            .get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated"))) =>
                {
                    // Explorer restarted. Never leave a hidden window without an icon.
                    let new_flags = if add_icon(hwnd) {
                        flags | TRAY
                    } else {
                        flags & !(TRAY | START_HIDDEN)
                    };
                    if new_flags != flags
                        && SetWindowSubclass(hwnd, Some(window_proc), ID, new_flags) == 0
                    {
                        remove(hwnd, new_flags);
                    }
                    if registered(hwnd) & TRAY == 0 && IsWindowVisible(hwnd) == 0 {
                        restore(hwnd);
                    }
                }
                _ => {}
            }
            DefSubclassProc(hwnd, message, wparam, lparam)
        }
    }

    fn hide_on_minimize(flags: usize) -> bool {
        flags & TRAY != 0 && flags & MINIMIZE_TO_TRAY != 0
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Explicitly run on an interactive desktop. Test builds have their
        // own mutex and HWND marker and never signal an installed LineSum.
        #[test]
        #[ignore = "uses a temporary native window and a second test process"]
        fn native_relaunch_and_quick_entry() {
            use crate::instance::{ACTIVATE, acquire_or_activate, attach};
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
                WS_OVERLAPPEDWINDOW,
            };
            const CHILD: &str = "LINESUM_TEST_SECOND_LAUNCH";
            if std::env::var_os(CHILD).is_some() {
                assert!(acquire_or_activate().unwrap().is_none());
                return;
            }
            let _primary = acquire_or_activate().unwrap().unwrap();
            unsafe {
                let hwnd = CreateWindowExW(
                    0,
                    w!("STATIC"),
                    w!("LineSum · 启动测试"),
                    WS_OVERLAPPEDWINDOW,
                    120,
                    120,
                    360,
                    120,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                );
                assert!(!hwnd.is_null());
                // Deliver the same message as a hotkey without taking over
                // any of the user's actual keyboard shortcuts.
                assert_ne!(
                    SetWindowSubclass(
                        hwnd,
                        Some(window_proc),
                        ID,
                        ATTACHED | HOTKEY | START_HIDDEN
                    ),
                    0
                );
                assert!(attach(hwnd));
                let relaunch = || {
                    let child = std::process::Command::new(std::env::current_exe().unwrap())
                        .args([
                            "--ignored",
                            "--exact",
                            "desktop::windows::tests::native_relaunch_and_quick_entry",
                        ])
                        .env(CHILD, "1")
                        .status()
                        .unwrap();
                    assert!(child.success());
                    let mut msg = MSG::default();
                    assert_ne!(
                        PeekMessageW(&mut msg, hwnd, ACTIVATE, ACTIVATE, PM_REMOVE),
                        0
                    );
                    DispatchMessageW(&msg);
                    assert_ne!(IsWindowVisible(hwnd), 0);
                    assert_eq!(IsIconic(hwnd), 0);
                    assert_eq!(registered(hwnd) & START_HIDDEN, 0);
                    assert_eq!(tray::take(hwnd), None);
                    eprintln!(
                        "relaunch: restored, foreground={}",
                        GetForegroundWindow() == hwnd
                    );
                };
                relaunch(); // silent launch
                relaunch(); // repeated activation is never a toggle
                ShowWindow(hwnd, SW_MINIMIZE);
                assert_ne!(IsIconic(hwnd), 0);
                relaunch(); // taskbar
                ShowWindow(hwnd, SW_MINIMIZE);
                ShowWindow(hwnd, SW_HIDE);
                relaunch(); // tray
                ShowWindow(hwnd, SW_HIDE);
                SendMessageW(hwnd, WM_HOTKEY, ID, 0);
                assert_ne!(IsWindowVisible(hwnd), 0);
                assert_eq!(tray::take(hwnd), Some(TrayAction::QuickEntry));
                if GetForegroundWindow() == hwnd {
                    SendMessageW(hwnd, WM_HOTKEY, ID, 0);
                    assert_ne!(IsIconic(hwnd), 0);
                    assert_eq!(tray::take(hwnd), None);
                }
                DestroyWindow(hwnd);
            }
        }

        #[test]
        fn silent_launch_suppresses_only_first_show_and_visible_style() {
            let mut pos = WINDOWPOS {
                flags: SWP_SHOWWINDOW | 1,
                ..Default::default()
            };
            let mut style = STYLESTRUCT {
                styleOld: 0,
                styleNew: WS_VISIBLE | 1,
            };
            unsafe {
                suppress_initial_show(WM_WINDOWPOSCHANGING, 0, (&raw mut pos) as LPARAM);
                suppress_initial_show(WM_STYLECHANGING, 0, (&raw mut style) as LPARAM);
                assert_eq!(style.styleNew, WS_VISIBLE | 1);
                suppress_initial_show(
                    WM_STYLECHANGING,
                    GWL_STYLE as WPARAM,
                    (&raw mut style) as LPARAM,
                );
            }
            assert_eq!(pos.flags, SWP_NOACTIVATE | 1);
            assert_eq!(style.styleNew, 1);
        }

        #[test]
        fn silent_launch_without_a_window_handle_fails_open() {
            let mut desktop = Desktop::default();
            let settings = DesktopSettings::default();
            desktop.request_silent_start();
            let frame = eframe::Frame::_new_kittest();
            assert!(desktop.update(&frame, &settings, 0).is_err());
            assert!(!desktop.attempted.unwrap().tray);
            assert!(!desktop.start_hidden && !settings.tray);
            assert!(desktop.update(&frame, &settings, 0).is_ok());
            assert!(!desktop.attempted.unwrap().tray);
        }

        #[test]
        fn tray_presence_does_not_change_minimize_policy() {
            assert!(!hide_on_minimize(TRAY));
            assert!(!hide_on_minimize(TRAY | START_HIDDEN));
            assert!(!hide_on_minimize(MINIMIZE_TO_TRAY));
            assert!(hide_on_minimize(TRAY | MINIMIZE_TO_TRAY));
        }

        #[test]
        fn edge_strips_use_monitor_local_bounds() {
            let work = RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            };
            let mut window = RECT {
                left: -1920,
                top: 60,
                right: -1120,
                bottom: 560,
            };
            assert_eq!(strip(window, work, 0).unwrap().right, 6);
            assert_eq!(strip(window, work, 12).unwrap().right, 18);
            window.left = -800;
            window.right = 0;
            assert_eq!(strip(window, work, 0).unwrap().left, 794);
            assert_eq!(strip(window, work, 24).unwrap().left, 770);
            window.right = -8;
            assert!(strip(window, work, 0).is_none());
            window.bottom = 1040;
            assert_eq!(strip(window, work, 0).unwrap().top, 974);
        }

        #[test]
        fn global_hotkey_leaves_system_edit_and_close_keys_available() {
            let mut s = DesktopSettings {
                ctrl: true,
                ..Default::default()
            };
            for key in [VK_A, VK_C, VK_X, VK_V, VK_Y, VK_Z] {
                s.key = key;
                assert!(s.modifiers().is_err());
            }
            s.key = VK_V;
            s.shift = true;
            assert!(s.modifiers().is_err());
            s.ctrl = false;
            s.shift = false;
            s.alt = true;
            s.key = VK_F4;
            assert!(s.modifiers().is_err());
            s.key = VK_F1;
            assert!(s.modifiers().is_ok());
        }

        #[test]
        fn hotkey_is_opt_in_and_does_not_capture_typing_by_default() {
            let mut settings = DesktopSettings::default();
            assert!(!settings.hotkey && !settings.tray);
            assert_eq!(key_name(settings.key), "F8");
            assert_eq!(settings.key_label(), "F8");
            assert_eq!(settings.modifiers(), Ok(MOD_NOREPEAT));
            settings.key = VK_A;
            assert!(settings.modifiers().is_err());
            settings.ctrl = true;
            settings.shift = true;
            assert_eq!(settings.key_label(), "Ctrl+Shift+A");
            assert_eq!(
                settings.modifiers(),
                Ok(MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT)
            );
        }
    }
}
