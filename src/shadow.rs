//! A hollow, soft-edged shadow inside the transparent native viewport.
//! The mesh deliberately has no center: a filled egui shadow would darken
//! the document when the editor is partly transparent.
use crate::{
    chrome::{CORNER_RADIUS, fills_screen},
    theme::{THEMES, Theme},
};
use eframe::egui::{self, Color32, Mesh, Rect};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Style {
    color: [u8; 3],
    size: u8,
    strength: u8,
}

impl Style {
    fn for_theme(theme: Theme) -> Self {
        // Borrow the hue of the theme's border (dark) or accent (light).
        // A dark window needs a deeper contact shadow than a white page.
        let dark = theme.ink.r() < 128;
        let tint = if dark { theme.border } else { theme.accent };
        let color = [tint.r(), tint.g(), tint.b()].map(|v| if dark { v / 3 } else { 12 + v / 3 });
        Self {
            color,
            size: 12,
            strength: if dark { 46 } else { 30 },
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ShadowSettings {
    enabled: bool,
    custom: [Option<Style>; THEMES.len()],
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            custom: [None; THEMES.len()],
        }
    }
}

impl ShadowSettings {
    fn style(&self, index: usize) -> Style {
        let mut style = self.custom[index].unwrap_or_else(|| Style::for_theme(THEMES[index]));
        style.size = style.size.clamp(4, 24);
        style.strength = style.strength.min(100);
        style
    }

    pub(crate) fn settings_ui(&mut self, ui: &mut egui::Ui, theme_index: usize) {
        let index = theme_index.min(THEMES.len() - 1);
        let default = Style::for_theme(THEMES[index]);
        let mut style = self.style(index);
        ui.scope(|ui| {
            ui.set_max_width(430.);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.enabled, "窗口阴影")
                    .on_hover_text("小窗口自动收窄阴影，最大化或全屏时隐藏。");
                ui.add_enabled_ui(self.enabled, |ui| {
                    ui.label("颜色");
                    crate::colors::button(ui, &mut style.color);
                });
                ui.weak(if self.custom[index].is_some() {
                    "本主题自定义"
                } else {
                    "跟随主题"
                });
                if ui
                    .add_enabled(self.custom[index].is_some(), egui::Button::new("恢复默认"))
                    .on_hover_text("恢复当前主题的阴影颜色、大小和深浅")
                    .clicked()
                {
                    style = default;
                }
            });
            ui.add_enabled_ui(self.enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().slider_width = 92.;
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.label("大小");
                    ui.add(egui::Slider::new(&mut style.size, 4..=24).suffix(" 点"));
                    ui.separator();
                    ui.label("深浅");
                    ui.add(egui::Slider::new(&mut style.strength, 0..=100).suffix("%"));
                });
            });
        });
        self.custom[index] = (style != default).then_some(style);
    }
}

pub(crate) fn begin_window(ctx: &egui::Context, settings: &ShadowSettings, theme: Theme) -> Rect {
    let outer = ctx.available_rect();
    if !settings.enabled || fills_screen(ctx) {
        return outer;
    }
    let index = THEMES
        .iter()
        .position(|t| t.name == theme.name)
        .unwrap_or(0);
    let style = settings.style(index);
    // Leave room for the compact toolbar at the 580 × 400 minimum size.
    let room = ((outer.width() - 560.).min(outer.height() - 380.) / 2.).floor();
    let pad = f32::from(style.size).min(room);
    if pad < 1. || style.strength == 0 {
        return outer;
    }
    // Reserve space through egui's layout, not by modifying RawInput. All
    // pointer positions (including IME and resizing) stay in viewport space.
    for panel in [
        egui::SidePanel::left("shadow_left"),
        egui::SidePanel::right("shadow_right"),
    ] {
        panel
            .frame(egui::Frame::NONE)
            .exact_width(pad)
            .resizable(false)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
    for panel in [
        egui::TopBottomPanel::top("shadow_top"),
        egui::TopBottomPanel::bottom("shadow_bottom"),
    ] {
        panel
            .frame(egui::Frame::NONE)
            .exact_height(pad)
            .resizable(false)
            .show_separator_line(false)
            .show(ctx, |_| {});
    }
    let body = ctx.available_rect();
    let key = (body, pad, style);
    let mesh = ctx.data_mut(|data| {
        let id = egui::Id::new("facit_window_shadow");
        let build = || (key, Arc::new(shadow_mesh(body, pad, style)));
        let cached = data.get_temp_mut_or_insert_with(id, build);
        if cached.0 != key {
            *cached = build();
        }
        Arc::clone(&cached.1)
    });
    ctx.layer_painter(egui::LayerId::background())
        .add(egui::Shape::mesh(mesh));
    body
}

// Normal CDF via a four-term erf approximation. The maximum error is
// smaller than one alpha level, without a per-pixel blur or intermediate texture.
fn gaussian_cdf(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let tail = 0.5 / (1. + z * (0.278393 + z * (0.230389 + z * (0.000972 + z * 0.078108)))).powi(4);
    if x < 0. { tail } else { 1. - tail }
}

const ARC: usize = 24;
const FLANK: usize = 10;
const RINGS: usize = 17;
const QUARTER: usize = 2 * FLANK + ARC + 1;

fn shadow_mesh(body: Rect, pad: f32, style: Style) -> Mesh {
    let [r, g, b] = style.color;
    let radius = f32::from(CORNER_RADIUS);
    let centers = body.shrink(radius);
    let sigma = 0.4 * pad;

    // A distance-only falloff makes corners as dark as straight edges.
    // Instead, integrate the Gaussian over the rounded window silhouette.
    // In corner coordinates the area at x < 0 is a half-strip; approximate
    // the remaining quarter circle with narrow strips of known height.
    const SLICES: usize = 32;
    let dx = radius / SLICES as f32;
    let strips: [(f32, f32); SLICES] = std::array::from_fn(|i| {
        let end = (i + 1) as f32 * dx;
        (end, (radius * radius - (end - dx * 0.5).powi(2)).sqrt())
    });
    let coverage = |p: egui::Vec2| {
        // Reflect at 45° so both halves of a corner have identical weights.
        let (x, y) = (p.x.min(p.y), p.x.max(p.y));
        let mut left = gaussian_cdf(-x / sigma);
        let mut mass = left * gaussian_cdf((radius - y) / sigma);
        for &(end, height) in &strips {
            let right = gaussian_cdf((end - x) / sigma);
            mass += (right - left) * gaussian_cdf((height - y) / sigma);
            left = right;
        }
        // At the middle of a straight side the contact mass is one half.
        (2. * mass).clamp(0., 1.)
    };

    // Evaluate just one quarter, including four sigma along each straight
    // side. More samples at the tangent avoid a kink where the arc begins.
    let mut quarter = Vec::with_capacity(QUARTER * RINGS);
    for spoke in 0..QUARTER {
        let (normal, along) = if spoke < FLANK {
            let t = (FLANK - spoke) as f32 / FLANK as f32;
            (egui::Vec2::Y, egui::vec2(-4. * sigma * t * t, 0.))
        } else if spoke > FLANK + ARC {
            let t = (spoke - FLANK - ARC) as f32 / FLANK as f32;
            (egui::Vec2::X, egui::vec2(0., -4. * sigma * t * t))
        } else {
            let angle = (spoke - FLANK) as f32 * std::f32::consts::FRAC_PI_2 / ARC as f32;
            let (sin, cos) = angle.sin_cos();
            (egui::vec2(sin, cos), egui::Vec2::ZERO)
        };
        for ring in 0..RINGS {
            let t = ring as f32 / (RINGS - 1) as f32;
            let point = normal * (radius + pad * t) + along;
            // Smoothly truncate the Gaussian tail to zero at the viewport.
            let u = (4. * (1. - t)).min(1.);
            let fade = u * u * (3. - 2. * u);
            let alpha = (2.55 * f32::from(style.strength) * coverage(point) * fade).round() as u8;
            quarter.push((point, Color32::from_rgba_unmultiplied(r, g, b, alpha)));
        }
    }

    // One continuous hollow mesh: neighboring strips share vertices, with
    // no overlapping edge quads, seams, or fill under the transparent editor.
    const SPOKES: usize = 4 * QUARTER;
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(SPOKES * RINGS);
    mesh.reserve_triangles(2 * SPOKES * (RINGS - 1));
    for (quadrant, center) in [
        centers.right_top(),
        centers.right_bottom(),
        centers.left_bottom(),
        centers.left_top(),
    ]
    .into_iter()
    .enumerate()
    {
        for &(p, color) in &quarter {
            let offset = match quadrant {
                0 => egui::vec2(p.x, -p.y),
                1 => egui::vec2(p.y, p.x),
                2 => egui::vec2(-p.x, p.y),
                _ => egui::vec2(-p.y, -p.x),
            };
            mesh.colored_vertex(center + offset, color);
        }
    }
    for spoke in 0..SPOKES {
        let next = (spoke + 1) % SPOKES;
        for ring in 0..RINGS - 1 {
            let a = (spoke * RINGS + ring) as u32;
            let b = (next * RINGS + ring) as u32;
            mesh.add_triangle(a, b, b + 1);
            mesh.add_triangle(a, b + 1, a + 1);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_follow_the_theme_and_keep_independent_overrides() {
        let mut settings = ShadowSettings::default();
        assert!(settings.enabled);
        let classic = settings.style(0);
        let porcelain = settings.style(3);
        assert_ne!(classic.color, porcelain.color);
        assert!(classic.strength > porcelain.strength);
        let custom = Style {
            color: [92, 72, 48],
            size: 19,
            strength: 57,
        };
        settings.custom[0] = Some(custom);
        assert_eq!(settings.style(3), porcelain);
        assert_eq!(settings.style(0), custom);
        settings.custom[0] = None;
        assert_eq!(settings.style(0), classic);
    }

    #[test]
    fn padding_uses_panel_layout_and_disappears_in_full_screen_modes() {
        let ctx = egui::Context::default();
        for (width, height, enabled, maximized, full, pad) in [
            (980., 680., true, false, false, 12.),
            (580., 400., true, false, false, 10.),
            (980., 680., false, false, false, 0.),
            (980., 680., true, true, false, 0.),
            (980., 680., true, false, true, 0.),
            (980., 680., true, false, false, 12.),
        ] {
            let settings = ShadowSettings {
                enabled,
                ..Default::default()
            };
            let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            let mut raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let viewport = raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            viewport.maximized = Some(maximized);
            viewport.fullscreen = Some(full);
            let output = ctx.run(raw, |ctx| {
                let body = begin_window(ctx, &settings, THEMES[0]);
                assert_eq!(body, screen.shrink(pad));
                assert_eq!(ctx.screen_rect(), screen);
                assert_eq!(ctx.available_rect(), body);
            });
            let has_mesh = output
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Mesh(_)));
            assert_eq!(has_mesh, pad > 0.);
        }
    }

    #[test]
    fn typing_frames_share_the_mesh_until_style_or_window_size_changes() {
        let ctx = egui::Context::default();
        let frame = |width, theme| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 640.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                begin_window(ctx, &ShadowSettings::default(), theme);
            });
            output
                .shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .unwrap()
        };
        let first = frame(900., THEMES[0]);
        assert!(Arc::ptr_eq(&first, &frame(900., THEMES[0])));
        let wider = frame(940., THEMES[0]);
        assert!(!Arc::ptr_eq(&first, &wider));
        assert!(!Arc::ptr_eq(&wider, &frame(940., THEMES[3])));
    }

    #[test]
    fn rounded_shadow_is_symmetric_and_continuous_at_both_tangents() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(980., 680.));
        let style = Style {
            strength: 100,
            ..Style::for_theme(THEMES[0])
        };
        for pad in [4., 12., 24.] {
            let mesh = shadow_mesh(screen.shrink(pad), pad, style);
            let (spokes, rest) = mesh.vertices.as_chunks::<RINGS>();
            assert!(rest.is_empty());
            assert_eq!(spokes.len(), 4 * QUARTER);
            assert_eq!(spokes[0][0].color.a(), 255);
            assert!(spokes[QUARTER / 2][0].color.a() < spokes[FLANK][0].color.a());
            for (i, spoke) in spokes.iter().enumerate() {
                let next = &spokes[(i + 1) % spokes.len()];
                let reflected = &spokes[QUARTER - 1 - i % QUARTER];
                assert!(spoke.windows(2).all(|w| w[0].color.a() >= w[1].color.a()));
                assert_eq!(spoke[RINGS - 1].color.a(), 0);
                for j in 0..RINGS {
                    let alpha = spoke[j].color.a();
                    assert!(alpha.abs_diff(reflected[j].color.a()) <= 1);
                    assert!(alpha.abs_diff(next[j].color.a()) <= 14);
                }
            }
        }
    }

    #[test]
    fn mesh_fades_out_without_painting_inside_the_window() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(980., 680.));
        let pad = 12.;
        let body = screen.shrink(pad);
        let mesh = shadow_mesh(body, pad, Style::for_theme(THEMES[0]));
        assert!(mesh.is_valid());
        let radius = f32::from(CORNER_RADIUS);
        let centers = body.shrink(radius);
        for v in &mesh.vertices {
            let d = (v.pos - centers.clamp(v.pos)).length() - radius;
            assert!((-0.001..=pad + 0.001).contains(&d));
            if d < 0.001 {
                assert!(v.color.a() > 0);
            } else if d > pad - 0.001 {
                assert_eq!(v.color.a(), 0);
            }
        }
        for triangle in mesh.triangles() {
            let [a, b, c] = triangle.map(|i| mesh.vertices[i as usize].pos.to_vec2());
            assert!(!centers.contains(((a + b + c) / 3.).to_pos2()));
        }
    }
}
