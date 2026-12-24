//! Windows sign-in is an explicit, per-user preference. Never persist a
//! second copy in the notebook settings or re-register it when moving LineSum.
use eframe::egui;

#[derive(Default)]
pub(crate) struct Startup {
    #[cfg(windows)]
    cached: Option<(std::time::Instant, Result<bool, String>)>,
}

impl Startup {
    #[cfg(windows)]
    pub(crate) fn settings_ui(&mut self, ui: &mut egui::Ui, silent_start: &mut bool) {
        use std::time::{Duration, Instant};

        // Only query while this page is being viewed. Polling does not
        // schedule a repaint or wake up an idle calculator.
        if self
            .cached
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5))
        {
            self.cached = Some((Instant::now(), windows::update(None)));
        }
        let mut enabled = matches!(self.cached, Some((_, Ok(true))));
        let available = matches!(self.cached, Some((_, Ok(_))));
        ui.horizontal_wrapped(|ui| {
            let check = ui
                .add_enabled(available, egui::Checkbox::new(&mut enabled, "开机自启动"))
                .on_hover_text("当前用户登录 Windows 时，自动打开此位置的程序。");
            if check.changed() {
                self.cached = Some((Instant::now(), windows::update(Some(enabled))));
            }
            ui.checkbox(silent_start, "静默启动").on_hover_text(
                "下次启动时直接收至系统托盘，单击图标恢复。手动启动也生效，不改变平时的最小化行为。",
            );
        });
        if let Some((_, Err(error))) = &self.cached {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.small_button("重新检测").clicked() {
                self.cached = None;
                ui.ctx().request_repaint();
            }
        }
    }

    #[cfg(not(windows))]
    pub(crate) fn settings_ui(&mut self, ui: &mut egui::Ui, silent_start: &mut bool) {
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(false, egui::Checkbox::new(&mut false, "开机自启动"))
                .on_disabled_hover_text("仅在 Windows 上可用。");
            ui.add_enabled(false, egui::Checkbox::new(silent_start, "静默启动"))
                .on_disabled_hover_text("仅在 Windows 上可用。");
        });
    }
}

#[cfg(windows)]
mod windows {
    use std::{ffi::OsString, io::ErrorKind, os::windows::ffi::OsStrExt, path::Path};
    use winreg::{
        RegKey, RegValue,
        enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
        types::ToRegValue,
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = env!("APP_BRAND");

    fn command(exe: &Path) -> Result<OsString, String> {
        if !exe.is_absolute() || exe.as_os_str().encode_wide().any(|c| c == 0 || c == 34) {
            return Err("程序路径无效，无法设置开机自启动。".into());
        }
        let mut line = OsString::from("\"");
        line.push(exe);
        line.push("\"");
        if line.encode_wide().count() > 260 {
            return Err("程序路径过长，请将程序移至较短的路径后重试。".into());
        }
        Ok(line)
    }

    fn owned(existing: Option<&RegValue<'_>>, expected: &RegValue<'_>) -> Result<bool, String> {
        match existing {
            None => Ok(false),
            Some(value) if value == expected => Ok(true),
            Some(_) => Err(format!(
                "已有其他位置或配置的 {NAME} 启动项，请先在 Windows 中检查该项。"
            )),
        }
    }

    pub(super) fn update(request: Option<bool>) -> Result<bool, String> {
        // Headless settings tests must not consult or change the host account.
        if cfg!(test) {
            return Ok(request.unwrap_or_default());
        }
        let exe = std::env::current_exe().map_err(|e| format!("读取程序路径失败：{e}"))?;
        let line = command(&exe)?;
        let expected = line.to_reg_value();
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let access = if request.is_some() {
            KEY_QUERY_VALUE | KEY_SET_VALUE
        } else {
            KEY_QUERY_VALUE
        };
        let key = match user.open_subkey_with_flags(RUN, access) {
            Ok(key) => key,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if request != Some(true) {
                    return Ok(false);
                }
                user.create_subkey_with_flags(RUN, access)
                    .map_err(|e| format!("创建用户启动项失败：{e}"))?
                    .0
            }
            Err(e) => return Err(format!("打开用户启动项失败：{e}")),
        };
        let read = || match key.get_raw_value(NAME) {
            Ok(value) => owned(Some(&value), &expected),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(format!("读取开机自启动状态失败：{e}")),
        };
        // Recheck the exact value and type on the write handle. In particular
        // a stale cached checkmark never authorizes removing a different path.
        let current = read()?;
        match request {
            Some(true) if !current => key.set_raw_value(NAME, &expected),
            Some(false) if current => key.delete_value(NAME),
            _ => return Ok(current),
        }
        .map_err(|e| format!("修改开机自启动失败：{e}"))?;
        read()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_the_exact_portable_copy_owns_its_entry() {
            let line = command(Path::new(r"D:\我的 工具\LineSum.exe")).unwrap();
            assert_eq!(line, "\"D:\\我的 工具\\LineSum.exe\"");
            let expected = line.to_reg_value();
            assert_eq!(owned(None, &expected), Ok(false));
            assert_eq!(owned(Some(&expected), &expected), Ok(true));
            let moved = command(Path::new(r"C:\LineSum.exe")).unwrap();
            assert!(owned(Some(&moved.to_reg_value()), &expected).is_err());
            assert!(owned(Some(&42_u32.to_reg_value()), &expected).is_err());
        }

        #[test]
        fn invalid_paths_do_not_form_startup_commands() {
            assert!(command(Path::new("LineSum.exe")).is_err());
            assert!(command(Path::new("D:\\a\"b.exe")).is_err());
            assert!(command(Path::new(&format!("D:\\{}\\LineSum.exe", "中".repeat(260)))).is_err());
        }
    }
}
