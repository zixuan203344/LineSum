#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui;
use facit::app::FacitApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Facit")
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([580.0, 400.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Facit",
        options,
        Box::new(|cc| Ok(Box::new(FacitApp::new(cc)))),
    )
}

fn app_icon() -> egui::IconData {
    const SIZE: usize = 32;
    let mut rgba = vec![0; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let i = (y * SIZE + x) * 4;
            let inside = (3..29).contains(&x) && (2..30).contains(&y);
            let display = (7..25).contains(&x) && (6..12).contains(&y);
            let key = ((7..13).contains(&x) || (16..22).contains(&x))
                && ((15..20).contains(&y) || (22..27).contains(&y));
            let color = if display {
                [25, 35, 49, 255]
            } else if key {
                [102, 217, 180, 255]
            } else if inside {
                [53, 67, 88, 255]
            } else {
                [0, 0, 0, 0]
            };
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
