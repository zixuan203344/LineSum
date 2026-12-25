pub mod app;
mod chrome;
mod colors;
mod desktop;
mod editor;
pub mod engine;
mod finance;
mod font_list;
mod inline_math;
#[cfg(windows)]
pub mod instance;
mod math;
mod notebook;
mod radix;
mod shadow;
mod speech;
mod startup;
mod syntax;
mod tex;
mod theme;
mod typefaces;
mod units;
mod update;

/// User-visible product name, Windows executable stem and default document.
pub const DISPLAY_NAME: &str = concat!(env!("APP_ZH"), " · ", env!("APP_BRAND"));
pub const DEFAULT_NOTE: &str = concat!(env!("APP_BRAND"), ".txt");

/// The viewport, taskbar and About page share the executable's mark.
pub fn app_icon() -> eframe::egui::IconData {
    eframe::egui::IconData {
        rgba: include_bytes!(concat!(env!("OUT_DIR"), "/", env!("APP_BRAND"), ".rgba")).to_vec(),
        width: 64,
        height: 64,
    }
}
