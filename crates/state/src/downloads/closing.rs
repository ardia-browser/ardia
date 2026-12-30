use super::{download_session, private_session};
use crate::ids::WindowId;
use crate::state::BrowserState;
use crate::windows::{BrowserWindow, WindowKind};

pub struct ClosingDownloads {
    pub active: usize,
    pub cancelled: usize,
}

pub fn downloads_on_close(state: &BrowserState, window: &WindowId) -> ClosingDownloads {
    let private = |w: &BrowserWindow| {
        if w.kind == WindowKind::Incognito {
            private_session(state, &w.profile_id)
        } else {
            None
        }
    };
    let session = state.windows.get(window).and_then(|w| private(w));
    let last = session.is_some()
        && !state
            .windows
            .values()
            .any(|w| &w.id != window && private(w) == session);
    let mut counts = ClosingDownloads {
        active: 0,
        cancelled: 0,
    };
    for d in state.downloads.items().iter().filter(|d| d.is_active()) {
        match download_session(state, d) {
            None => counts.active += 1,
            other if other == session => {
                counts.active += 1;
                if last {
                    counts.cancelled += 1;
                }
            }
            _ => {}
        }
    }
    counts
}
