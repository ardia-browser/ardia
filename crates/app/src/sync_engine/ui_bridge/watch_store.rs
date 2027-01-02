use super::{AppCoordinator, HeldChoice, SyncChoice, SyncInit};
use state::BrowserState;
use state::actions::Topics;
use sync::adapters::pinned::open_tabs::closed_open_tabs;

impl SyncInit {
    fn hold_closes(&mut self, before: &BrowserState, after: &BrowserState) {
        if std::ptr::eq(before.closed.tabs.as_slice(), after.closed.tabs.as_slice())
            && std::ptr::eq(
                before.closed.groups.as_slice(),
                after.closed.groups.as_slice(),
            )
        {
            return;
        }
        let closes = closed_open_tabs(before, after, false);
        if closes.is_empty() {
            return;
        }
        if let Some(HeldChoice {
            choice: SyncChoice::ClosedTabs(pending),
            ..
        }) = self.choices.last_mut()
        {
            pending.extend(closes);
        } else {
            self.choices.push(HeldChoice {
                choice: SyncChoice::ClosedTabs(closes),
                ack: None,
            });
        }
    }
}

pub(crate) fn watch_store(coordinator: &AppCoordinator) {
    let previous = parking_lot::Mutex::new(coordinator.store.read(BrowserState::tab_diff_snapshot));
    let weak = coordinator.weak();
    let topics = Topics::TABS
        | Topics::BOOKMARKS
        | Topics::SETTINGS
        | Topics::PROFILES
        | Topics::GROUPS
        | Topics::WINDOWS
        | Topics::PINS
        | Topics::FOCUS;
    let subscription =
        coordinator
            .store
            .subscribe(state::Interest::Topics(topics), move |update| {
                let Some(app) = weak.upgrade() else { return };
                let next = update.state.tab_diff_snapshot();
                let prev = std::mem::replace(&mut *previous.lock(), next);
                let engine = {
                    let mut bridge = app.bridge.lock();
                    let Some(engine) = bridge.sync_engine.clone() else {
                        if !bridge.sync_init.closed && !app.pages_end_with_the_app() {
                            bridge.sync_init.hold_closes(&prev, &update.state);
                        }
                        return;
                    };
                    engine
                };
                engine.note_pin_choices(&prev, &update.state);
                if !engine.enabled() {
                    return;
                }
                let closes = closed_open_tabs(&prev, &update.state, engine.host().quitting());
                engine.record_open_tab_closes(&closes);
                let edited = update.changes.topics.intersects(
                    Topics::BOOKMARKS | Topics::SETTINGS | Topics::PROFILES | Topics::GROUPS,
                );
                if edited {
                    engine.note_store_edit();
                }
            });
    coordinator.bridge.lock().sync_init.store_watch = Some(subscription);
}
