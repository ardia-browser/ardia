use super::*;

#[derive(IntoElement)]
pub(super) struct MeetingLabel {
    pub(super) host: Arc<dyn crate::UiHost>,
    pub(super) group: String,
    pub(super) p: crate::look::Palette,
}

const MEETING_LABEL_REFRESH: std::time::Duration = std::time::Duration::from_secs(5);

thread_local! {
    static MEETING_TICK: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

impl RenderOnce for MeetingLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let live = self.host.live();
        let Some(live) = live.filter(|live| {
            live.meeting_groups
                .get(&self.group)
                .is_some_and(|m| m.ended_at.is_none() && m.end.is_some())
        }) else {
            return div();
        };
        let due = MEETING_TICK.with(|t| {
            let now = motion_clock::now();
            let due = t.get().is_none_or(|at| now >= at);
            if due {
                t.set(Some(now + MEETING_LABEL_REFRESH));
            }
            due
        });
        if due {
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(MEETING_LABEL_REFRESH).await;
                    let _ = cx.update(|window, _| window.refresh());
                })
                .detach();
        }
        div().children(crate::live::views::meeting_time_label(
            &self.p,
            &live,
            &self.group,
            motion_clock::now_ms(),
        ))
    }
}
