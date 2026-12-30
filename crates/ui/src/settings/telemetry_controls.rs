use super::SettingsWindowView;
use gpui::Context;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DailyCountSave {
    Idle,
    Saving,
    Failed,
}

impl SettingsWindowView {
    pub(super) fn set_daily_count(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.daily_count_save == DailyCountSave::Saving {
            return;
        }
        let host = self.host.clone();
        let scope = telemetry::scope::Carried::here();
        self.daily_count_save = DailyCountSave::Saving;
        cx.notify();
        let save = cx
            .background_executor()
            .spawn(async move { scope.run(|| host.set_daily_count_enabled(enabled)) });
        cx.spawn(async move |this, cx| {
            let saved = save.await;
            let _ = this.update(cx, |view, cx| {
                view.daily_count_save = if saved {
                    DailyCountSave::Idle
                } else {
                    DailyCountSave::Failed
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn set_usage_sharing(&self, enabled: bool, cx: &mut Context<Self>) {
        self.host
            .set_sharing(enabled, telemetry::SharingSource::Settings, None);
        cx.notify();
    }
}
