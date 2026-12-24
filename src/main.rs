#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui;
use linesum::{DISPLAY_NAME, app::NotebookApp};

fn main() -> eframe::Result<()> {
    // Secondary launches must not open the document, load fonts, register a
    // second hotkey or initialize another graphics device.
    #[cfg(windows)]
    let _instance = match linesum::instance::acquire_or_activate() {
        Ok(Some(guard)) => guard,
        Ok(None) => return Ok(()),
        Err(error) => {
            rfd::MessageDialog::new()
                .set_title(DISPLAY_NAME)
                .set_level(rfd::MessageLevel::Warning)
                .set_description(format!("无法启动或唤起行算，请稍后重试。\n{error}"))
                .show();
            return Ok(());
        }
    };

    // Overlap the CJK font read with native window / graphics initialization.
    // If the worker cannot start, the UI uses the same lazy initializer.
    let _ = std::thread::Builder::new()
        .name("startup-fonts".into())
        .spawn(linesum::app::preload_fonts);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(DISPLAY_NAME)
            // Preserve the existing eframe settings, history and window
            // placement across the rebrand, independently of the title.
            .with_app_id("Facit")
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([580.0, 400.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(linesum::app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        DISPLAY_NAME,
        options,
        Box::new(|cc| Ok(Box::new(NotebookApp::new(cc)))),
    )
}
