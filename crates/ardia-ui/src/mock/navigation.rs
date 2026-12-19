use super::*;

pub const ZOOM_LEVELS: [f64; 17] = [
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    0.75,
    0.8,
    0.9,
    1.0,
    1.1,
    1.25,
    1.5,
    1.75,
    2.0,
    2.5,
    3.0,
    4.0,
    5.0,
];

pub fn zoom_after(current: f64, direction: i32) -> f64 {
    let at = ZOOM_LEVELS
        .iter()
        .position(|level| (level - current).abs() < 0.005)
        .unwrap_or_else(|| {
            ZOOM_LEVELS
                .iter()
                .position(|level| *level > current)
                .unwrap_or(ZOOM_LEVELS.len() - 1)
        });
    let next = match direction.signum() {
        1 => (at + 1).min(ZOOM_LEVELS.len() - 1),
        -1 => at.saturating_sub(1),
        _ => return 1.0,
    };
    ZOOM_LEVELS[next]
}

impl MockUiHost {
    pub(super) fn navigate(&self, window: WindowId, tab: TabId, input: String) {
        self.record(HostCall::Navigate {
            window,
            tab: tab.clone(),
            input: input.clone(),
        });
        self.act(Action::Navigate {
            tab: tab.clone(),
            input,
        });
        let pending = self.store.read(|state| {
            state
                .tab(tab.as_str())
                .and_then(|t| t.live.navigation.clone())
        });
        if let Some(url) = pending {
            self.act(Action::UpdatePage {
                tab,
                update: PageUpdate {
                    url: Some(url),
                    loading: Some(false),
                    progress: Some(1.0),
                    ..PageUpdate::default()
                },
            });
        }
    }

    pub(super) fn zoom_step(&self, tab: TabId, direction: i32) {
        self.record(HostCall::ZoomStep {
            tab: tab.clone(),
            direction,
        });
        let (current, default) = self.store.read(|state| {
            (
                state.tab(tab.as_str()).map_or(1.0, |t| t.zoom),
                state.settings.page_zoom(),
            )
        });
        let zoom = if direction == 0 {
            default
        } else {
            zoom_after(current, direction)
        };
        self.act(Action::SetZoom { tab, zoom });
    }

    pub(super) fn toggle_open_when_done(&self, download_id: String) {
        self.record(HostCall::OpenWhenDone(download_id.clone()));
        let mut recorded = self.recorded.lock();
        if let Some(at) = recorded
            .open_when_done
            .iter()
            .position(|id| *id == download_id)
        {
            recorded.open_when_done.remove(at);
        } else {
            recorded.open_when_done.push(download_id);
        }
    }
}
