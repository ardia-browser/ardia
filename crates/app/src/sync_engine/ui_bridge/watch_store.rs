use state::actions::Topics;
use state::{BrowserState, ProfileId};
use sync::adapters::pinned::open_tabs::closed_open_tabs;

use super::{HeldChoice, SyncChoice, SyncInit, apply_choice, running};
use crate::coordinator::AppCoordinator;

impl SyncInit {
    fn hold_closes(&mut self, closes: Vec<(ProfileId, String)>) {
        if let Some(HeldChoice {
            choice: SyncChoice::ClosedTabs(held),
            ..
        }) = self.choices.last_mut()
        {
            held.extend(closes);
        } else {
            self.choices.push(HeldChoice {
                choice: SyncChoice::ClosedTabs(closes),
                ack: None,
            });
        }
    }
}

fn record_closes(coordinator: &AppCoordinator, closes: Vec<(ProfileId, String)>) {
    if closes.is_empty() {
        return;
    }
    let engine = {
        let mut bridge = coordinator.bridge.lock();
        if bridge.sync_engine.is_none() && !bridge.sync_init.closed {
            bridge.sync_init.hold_closes(closes);
            return;
        }
        bridge.sync_engine.clone()
    };
    if let Some(engine) = engine {
        let choice = SyncChoice::ClosedTabs(closes);
        apply_choice(&engine, HeldChoice { choice, ack: None });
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
                let Some(coordinator) = weak.upgrade() else {
                    return;
                };
                let next = update.state.tab_diff_snapshot();
                let prev = std::mem::replace(&mut *previous.lock(), next);
                let engine = running(&coordinator);
                if let Some(engine) = &engine {
                    engine.note_pin_choices(&prev, &update.state);
                    if !engine.enabled() {
                        return;
                    }
                }
                let quitting = engine.as_ref().map_or_else(
                    || coordinator.pages_end_with_the_app(),
                    |engine| engine.host().quitting(),
                );
                let closes = closed_open_tabs(&prev, &update.state, quitting);
                record_closes(&coordinator, closes);
                let edited = update.changes.topics.intersects(
                    Topics::BOOKMARKS | Topics::SETTINGS | Topics::PROFILES | Topics::GROUPS,
                );
                if edited && let Some(engine) = engine {
                    engine.note_store_edit();
                }
            });
    coordinator.bridge.lock().sync_init.store_watch = Some(subscription);
}
