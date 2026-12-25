//! egui's pointer click count spans widgets. Opening or folding a row needs
//! two consecutive clicks on the same item, independent of preceding clicks.
use eframe::egui;

#[derive(Clone, Default)]
pub(super) struct RowClick(Option<(egui::Id, f64)>);

impl RowClick {
    pub(super) fn is_pair(&mut self, ctx: &egui::Context, id: egui::Id) -> bool {
        let now = ctx.input(|i| i.time);
        let delay = ctx.options(|o| o.input_options.max_double_click_delay);
        if let Some((last, time)) = self.0.take()
            && last == id
            && now - time <= delay
        {
            return true;
        }
        self.0 = Some((id, now));
        false
    }

    pub(super) fn finish_frame(&mut self, ctx: &egui::Context) {
        // A click elsewhere (including a context menu) breaks the pair.
        if let Some((_, time)) = self.0
            && ctx.input(|i| i.time != time && i.pointer.any_click())
        {
            self.0 = None;
        }
    }
}
