#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui;
use linesum::{DISPLAY_NAME, app::NotebookApp};

fn main() -> eframe::Result<()> {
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
