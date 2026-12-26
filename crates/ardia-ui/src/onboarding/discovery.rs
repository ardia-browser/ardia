use super::{OnboardingWindowView, source};
use gpui::Context;

impl OnboardingWindowView {
    pub(super) fn refresh_tiles(&mut self, cx: &mut Context<Self>) {
        let detected: Vec<String> = self
            .host
            .import_browsers()
            .unwrap_or_default()
            .into_iter()
            .map(|browser| browser.id)
            .collect();
        if self.tiles.is_empty() {
            self.tiles = source::source_tiles(|_| false, &detected);
        }
        self.tile_probe = Some(cx.spawn(async move |this, cx| {
            let tiles = cx
                .background_executor()
                .spawn(async move {
                    source::source_tiles(|path| std::path::Path::new(path).exists(), &detected)
                })
                .await;
            let _ = this.update(cx, |view, cx| view.apply_tiles(tiles, cx));
        }));
    }

    fn apply_tiles(&mut self, tiles: Vec<source::SourceTile>, cx: &mut Context<Self>) {
        if self.tiles == tiles {
            return;
        }
        let before = std::mem::replace(&mut self.tiles, tiles);
        cx.notify();
        let reconciled = source::reconciled_source(self.flow.source, &before, &self.tiles);
        if reconciled != self.flow.source {
            self.flow.follow_tile(reconciled);
        }
    }
}
