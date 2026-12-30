use super::*;
use crate::plugins::v3::state_changes::{
    Changed, Event, deleted_history, history_counts, profile_ids,
};

struct StateSnapshot {
    tabs: Arc<state::state::TabMap>,
    windows: Arc<state::state::WindowMap>,
    groups: Weak<state::groups::Groups>,
    splits: Weak<state::state::SplitMap>,
    focus_order: Arc<Vec<WindowId>>,
    profiles: Weak<state::state::ProfileMap>,
    window_order: Arc<Vec<WindowId>>,
    profile_order: Weak<Vec<ProfileId>>,
    settings: Weak<state::settings::Settings>,
    history: Weak<state::history::HistoryMap>,
    bookmarks: Weak<state::state::BookmarkMap>,
    downloads: Weak<state::downloads::DownloadList>,
    closed: Weak<state::closed::ClosedLists>,
}

impl StateSnapshot {
    fn capture(state: &BrowserState) -> Self {
        Self {
            tabs: Arc::clone(&state.tabs),
            windows: Arc::clone(&state.windows),
            groups: Arc::downgrade(&state.groups),
            splits: Arc::downgrade(&state.splits),
            focus_order: Arc::clone(&state.focus_order),
            profiles: Arc::downgrade(&state.profiles),
            window_order: Arc::clone(&state.window_order),
            profile_order: Arc::downgrade(&state.profile_order),
            settings: Arc::downgrade(&state.settings),
            history: Arc::downgrade(&state.history),
            bookmarks: Arc::downgrade(&state.bookmarks),
            downloads: Arc::downgrade(&state.downloads),
            closed: Arc::downgrade(&state.closed),
        }
    }
}

#[derive(Default)]
pub(super) struct StateWatch {
    last: Option<StateSnapshot>,
    history_counts: HashMap<String, usize>,
    profiles: BTreeSet<String>,
}

impl StateWatch {
    pub(super) fn prime(&mut self, state: &Arc<BrowserState>, private_windows: bool) {
        self.history_counts = history_counts(state);
        self.profiles = profile_ids(state, private_windows);
        self.last = Some(StateSnapshot::capture(state));
    }

    pub(super) fn diff(
        &mut self,
        state: &Arc<BrowserState>,
        history_deleted_profiles: &[ProfileId],
        private_windows: bool,
    ) -> Vec<Event> {
        let Some(previous) = self.last.replace(StateSnapshot::capture(state)) else {
            self.prime(state, private_windows);
            return Vec::new();
        };
        let mut changed = Changed::default();
        if !Arc::ptr_eq(&previous.tabs, &state.tabs) {
            for (id, tab) in state.tabs.iter() {
                if window_visible(state, &tab.window_id, private_windows)
                    && previous
                        .tabs
                        .get(id)
                        .is_none_or(|old| !Arc::ptr_eq(old, tab))
                {
                    changed.tabs.push(id.to_string());
                }
            }
            for (id, old) in previous.tabs.iter() {
                if visible_in(&previous.windows, &old.window_id, private_windows)
                    && !state.tabs.contains_key(id)
                {
                    changed.removed_tabs.push(id.to_string());
                }
            }
        }
        if !Arc::ptr_eq(&previous.windows, &state.windows)
            || !Arc::ptr_eq(&previous.window_order, &state.window_order)
            || !Arc::ptr_eq(&previous.focus_order, &state.focus_order)
        {
            let was_visible = |id: &&WindowId| visible_in(&previous.windows, id, private_windows);
            let visible = |id: &&WindowId| window_visible(state, id, private_windows);
            for (id, window) in state.windows.iter() {
                if visible(&id)
                    && previous
                        .windows
                        .get(id)
                        .is_none_or(|old| !Arc::ptr_eq(old, window))
                {
                    changed.windows.push(id.to_string());
                }
            }
            changed.window_topic = !changed.windows.is_empty()
                || previous
                    .windows
                    .keys()
                    .any(|id| was_visible(&id) && !state.windows.contains_key(id))
                || !previous
                    .window_order
                    .iter()
                    .filter(was_visible)
                    .eq(state.window_order.iter().filter(visible))
                || !previous
                    .focus_order
                    .iter()
                    .filter(was_visible)
                    .eq(state.focus_order.iter().filter(visible));
        }
        let profiles_changed = replaced(&previous.profiles, &state.profiles)
            || replaced(&previous.profile_order, &state.profile_order);
        let history_changed =
            replaced(&previous.history, &state.history) || !history_deleted_profiles.is_empty();
        changed.flags = [
            replaced(&previous.groups, &state.groups),
            replaced(&previous.splits, &state.splits),
            profiles_changed,
            replaced(&previous.settings, &state.settings),
            history_changed,
            replaced(&previous.bookmarks, &state.bookmarks),
            replaced(&previous.downloads, &state.downloads),
            replaced(&previous.closed, &state.closed),
        ];
        let mut events = Vec::from_iter(changed.event());
        if history_changed {
            let deleted = deleted_history(
                state,
                &mut self.history_counts,
                history_deleted_profiles,
                private_windows,
            );
            events.extend(deleted.into_iter().map(|(_, event)| event));
        }
        if profiles_changed {
            let current = profile_ids(state, private_windows);
            for removed in self.profiles.difference(&current) {
                events.push(("profileDeleted", json!({ "profileId": removed })));
            }
            self.profiles = current;
        }
        events
    }
}

fn replaced<T>(was: &Weak<T>, now: &Arc<T>) -> bool {
    !was.ptr_eq(&Arc::downgrade(now))
}

pub(super) fn watch_state(ctx: &Arc<PluginCtx>) {
    let private_windows = ctx.effective.private_windows;
    let watch = Arc::new(Mutex::new(StateWatch::default()));
    if let Some(state) = ctx.env.state() {
        watch.lock().prime(&state, private_windows);
    }
    let weak: Weak<PluginCtx> = Arc::downgrade(ctx);
    let guard = ctx.env.watch_updates(Box::new(move |update| {
        let Some(ctx) = weak.upgrade() else {
            return;
        };
        if !ctx.alive() {
            return;
        }
        let events = watch.lock().diff(
            &update.state,
            &update.history_deleted_profiles,
            private_windows,
        );
        for (name, payload) in events {
            ctx.emit(MODULE, name, &payload);
        }
    }));
    if let Some(guard) = guard {
        ctx.teardown.on_close(Box::new(move || drop(guard)));
    }
}
