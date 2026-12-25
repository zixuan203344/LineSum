//! Keep the notebook width independent of both resizable left panels.
//! eframe persists the *whole* window, including any open sidebars.
use super::{Desktop, egui, fills_screen};

#[derive(Default)]
pub(super) struct SidebarLayout {
    panels: Option<f32>,
    base: f32,
    observed: f32,
    requested: f32,
    shifted: f32,
}

const MIN_WIDTH: f32 = 580.;

impl SidebarLayout {
    /// Returns the amount of horizontal space the OS window cannot supply.
    /// Measure actual panel widths, not defaults: panels can reopen resized,
    /// and their visibility can also change in Settings or via a shortcut.
    pub(super) fn reserve(&mut self, ctx: &egui::Context, desktop: &Desktop, panels: f32) -> f32 {
        let screen = ctx.screen_rect();
        let width = screen.width();
        let (minimized, rect, monitor, dragging) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.minimized == Some(true),
                v.outer_rect,
                v.monitor_size,
                i.pointer.primary_down(),
            )
        });
        if minimized || width <= 0. {
            return 0.;
        }
        let previous = *self.panels.get_or_insert(panels);
        if fills_screen(ctx) {
            // Do not leave maximized mode. Apply any change to the normal
            // window only after it is restored.
            return panels;
        }
        let cache = egui::Id::new("linesum-sidebar-reserve");
        if self.observed == 0. {
            let extra = ctx
                .data_mut(|d| d.get_persisted::<f32>(cache))
                .unwrap_or(0.);
            self.base = (width - previous + extra.clamp(0., previous)).max(MIN_WIDTH);
        } else if (width - self.observed).abs() > 1. && (width - self.requested).abs() > 1. {
            // A manual resize establishes a new editing width.
            self.base = (width - previous).max(MIN_WIDTH);
            self.shifted = 0.;
            ctx.data_mut(|d| d.insert_persisted(cache, (self.base + previous - width).max(0.)));
        }
        self.observed = width;
        if (width - self.requested).abs() <= 1. {
            self.requested = 0.;
        }
        let desired = self.base + panels;
        // Moving the outer window under a dragged splitter would feed back
        // into the splitter's next mouse position. Fit it on release instead.
        if !dragging && (panels - previous).abs() > 0.5 {
            self.panels = Some(panels);
            let bounds = work_area(desktop, ctx).or_else(|| {
                let size = monitor?;
                let rect = rect?;
                (rect.center().x >= 0. && rect.center().x <= size.x).then_some((0., size.x))
            });
            let target = desired
                .min(bounds.map_or(f32::INFINITY, |(l, r)| r - l))
                .max(MIN_WIDTH);
            self.requested = target;
            // Persist only unapplied growth, not a second copy of window size.
            ctx.data_mut(|d| d.insert_persisted(cache, (desired - target).max(0.)));
            if (target - width).abs() > 0.5 {
                if let (Some(rect), Some((left, right))) = (rect, bounds) {
                    let (x, shifted) = fit_left(
                        rect.left(),
                        target - width,
                        self.shifted,
                        left,
                        right - target,
                    );
                    self.shifted = shifted;
                    if (x - rect.left()).abs() > 0.5 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                            x,
                            rect.top(),
                        )));
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    target,
                    screen.height(),
                )));
                ctx.request_repaint();
            }
            if panels == 0. {
                self.shifted = 0.;
            }
        }
        // Also reserve the space during the frame before a resize arrives.
        if panels == 0. {
            0.
        } else {
            (desired - width).max(0.)
        }
    }
}

fn fit_left(x: f32, growth: f32, shifted: f32, left: f32, max_left: f32) -> (f32, f32) {
    // Expand toward the left first. If that edge is pinned, grow right.
    // Undo only the amount the window was actually moved.
    let new_x = (x - growth.max(-shifted)).clamp(left, max_left.max(left));
    (new_x, (shifted + x - new_x).max(0.))
}

#[cfg(windows)]
fn work_area(desktop: &Desktop, ctx: &egui::Context) -> Option<(f32, f32)> {
    desktop.work_area_x(ctx.pixels_per_point())
}

#[cfg(not(windows))]
fn work_area(_: &Desktop, _: &egui::Context) -> Option<(f32, f32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expansion_at_monitor_edges_is_reversible() {
        for x in [-1920., -1870., -1530., -1010.] {
            let (open, shifted) = fit_left(x, 370., 0., -1920., -1350.);
            assert!(open >= -1920. && open + 1350. <= 0.);
            assert_eq!(fit_left(open, -370., shifted, -1920., -980.), (x, 0.));
        }
    }
}
