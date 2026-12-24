//! Whole-window presets. Each foreground palette is designed against its
//! matching editor background, not reused between light and dark canvases.
use eframe::egui::{self, Color32};

// The original ten entries are stored as fixed-length tuples in user settings.
// Keep their wire format stable when adding separately stored colors.
pub type Palette = [[u8; 3]; 10];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub syntax: Palette,
    pub global_variable: [u8; 3],
    pub accent: Color32,
    pub muted: Color32,
    pub ink: Color32,
    pub border: Color32,
    pub error: Color32,
    pub lock: Color32,
    panel: Color32,
    dark: bool,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// Palette order matches syntax::Kind: plain, number, operator, variable,
// function, keyword, unit, label, comment, invalid.
pub const THEMES: [Theme; 6] = [
    Theme {
        name: "经典",
        dark: true,
        panel: rgb(0x0e1219),
        ink: rgb(0x121720),
        border: rgb(0x303b4b),
        accent: rgb(0x70e2be),
        muted: rgb(0x97a8c0),
        error: rgb(0xfa8e93),
        lock: rgb(0xffdb71),
        global_variable: [198, 235, 128],
        syntax: [
            [212, 218, 230],
            [240, 193, 123],
            [239, 137, 182],
            [123, 198, 249],
            [202, 157, 255],
            [249, 156, 122],
            [122, 218, 177],
            [157, 190, 202],
            [142, 155, 176],
            [255, 112, 119],
        ],
    },
    Theme {
        name: "深海",
        dark: true,
        panel: rgb(0x071826),
        ink: rgb(0x0b2132),
        border: rgb(0x214862),
        accent: rgb(0x67deff),
        muted: rgb(0x93b7ca),
        error: rgb(0xff9097),
        lock: rgb(0xffde83),
        global_variable: [255, 157, 94],
        syntax: [
            [214, 233, 249],
            [105, 223, 250],
            [193, 177, 255],
            [134, 179, 255],
            [255, 189, 224],
            [255, 207, 132],
            [100, 235, 209],
            [141, 200, 228],
            [133, 167, 182],
            [255, 121, 135],
        ],
    },
    Theme {
        name: "琥珀",
        dark: true,
        panel: rgb(0x211914),
        ink: rgb(0x2b211b),
        border: rgb(0x594436),
        accent: rgb(0xffcb63),
        muted: rgb(0xc7ae93),
        error: rgb(0xff9891),
        lock: rgb(0xffdf88),
        global_variable: [201, 163, 255],
        syntax: [
            [242, 228, 206],
            [255, 203, 99],
            [253, 141, 101],
            [237, 211, 174],
            [213, 228, 137],
            [244, 157, 174],
            [140, 213, 218],
            [205, 179, 155],
            [172, 160, 146],
            [255, 109, 107],
        ],
    },
    Theme {
        name: "白瓷",
        dark: false,
        panel: rgb(0xeff3f8),
        ink: rgb(0xffffff),
        border: rgb(0xcdd7e6),
        accent: rgb(0x006d72),
        muted: rgb(0x50647c),
        error: rgb(0xac2041),
        lock: rgb(0x885207),
        global_variable: [0, 111, 129],
        syntax: [
            [31, 48, 72],
            [147, 65, 2],
            [161, 32, 103],
            [19, 76, 174],
            [99, 40, 156],
            [124, 70, 0],
            [0, 109, 74],
            [58, 99, 118],
            [87, 105, 129],
            [173, 29, 44],
        ],
    },
    Theme {
        name: "竹青",
        dark: false,
        panel: rgb(0xe4efe9),
        ink: rgb(0xf6fcf8),
        border: rgb(0xb5cebf),
        accent: rgb(0x006347),
        muted: rgb(0x45645b),
        error: rgb(0xa52236),
        lock: rgb(0x795009),
        global_variable: [73, 98, 0],
        syntax: [
            [30, 54, 45],
            [128, 68, 0],
            [155, 36, 73],
            [60, 69, 157],
            [129, 44, 116],
            [24, 83, 138],
            [0, 102, 78],
            [45, 90, 106],
            [78, 103, 93],
            [168, 25, 39],
        ],
    },
    Theme {
        name: "暖纸",
        dark: false,
        panel: rgb(0xf5ecdc),
        ink: rgb(0xfffbef),
        border: rgb(0xd9c8ae),
        accent: rgb(0x8d3e08),
        muted: rgb(0x715f4b),
        error: rgb(0xab2237),
        lock: rgb(0x7e5000),
        global_variable: [0, 113, 107],
        syntax: [
            [59, 50, 39],
            [149, 60, 7],
            [146, 33, 66],
            [9, 77, 147],
            [109, 46, 135],
            [116, 73, 6],
            [13, 99, 56],
            [73, 94, 100],
            [108, 97, 82],
            [168, 30, 28],
        ],
    },
];

impl Theme {
    pub fn apply(self, ctx: &egui::Context) {
        // Preserve app-specific fonts and spacing when changing egui modes.
        let mut style = (*ctx.style()).clone();
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let [r, g, b] = self.syntax[0];
        let text = Color32::from_rgb(r, g, b);
        let button = self.panel.lerp_to_gamma(text, 0.09);
        let hover = button.lerp_to_gamma(self.accent, 0.10);
        let active = button.lerp_to_gamma(self.accent, 0.19);
        for (widget, fill, outline) in [
            (&mut v.widgets.noninteractive, self.panel, self.border),
            (&mut v.widgets.inactive, button, self.border),
            (&mut v.widgets.hovered, hover, self.accent),
            (&mut v.widgets.active, active, self.accent),
            (&mut v.widgets.open, active, self.accent),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke.color = outline;
            widget.fg_stroke.color = text;
        }
        v.panel_fill = self.panel;
        v.window_fill = self.ink;
        v.window_stroke.color = self.border;
        v.extreme_bg_color = self.ink;
        v.faint_bg_color = self.panel;
        v.code_bg_color = button;
        v.selection.bg_fill = self.ink.lerp_to_gamma(self.accent, 0.23);
        v.selection.stroke.color = self.accent;
        v.text_cursor.stroke.color = self.accent;
        v.hyperlink_color = self.accent;
        v.error_fg_color = self.error;
        v.warn_fg_color = self.lock;
        style.visuals = v;
        ctx.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let linear = |x: u8| {
            let s = x as f32 / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    #[test]
    fn defaults_contrast_with_the_matching_canvas() {
        for t in THEMES {
            let bg = luminance(t.ink);
            let syntax = t.syntax.map(|[r, g, b]| Color32::from_rgb(r, g, b));
            let [r, g, b] = t.global_variable;
            for fg in syntax
                .into_iter()
                .chain([Color32::from_rgb(r, g, b)])
                .chain([t.accent, t.muted, t.lock, t.error])
            {
                let lum = luminance(fg);
                let ratio = (bg.max(lum) + 0.05) / (bg.min(lum) + 0.05);
                assert!(ratio >= 4.5, "{}: {fg:?} contrast {ratio}", t.name);
            }
        }
    }

    #[test]
    fn changing_presets_updates_the_entire_ui() {
        let ctx = egui::Context::default();
        for t in THEMES {
            t.apply(&ctx);
            let style = ctx.style();
            assert_eq!(style.visuals.dark_mode, t.dark);
            assert_eq!(style.visuals.panel_fill, t.panel);
            assert_eq!(style.visuals.window_fill, t.ink);
            assert_eq!(style.visuals.error_fg_color, t.error);
        }
    }
}
