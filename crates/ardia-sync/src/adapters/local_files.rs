use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use ardia_state::actions::Action;
use ardia_state::model::TabPage;
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState,
};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_state::tabs::Tab;
use ardia_state::windows::{Toast, ToastKind};
use ardia_state::{BrowserState, ProfileId, TabId};
use serde_json::Value;

use super::pinned::open_tabs::{Mode, holds_open_tabs, mode, regular_open_tab};
use super::pinned::{home_window, new_tab_id, pinned_members};
use super::{CycleContext, DEVICE};
use crate::file_exchange::{
    Ledger, OpenedThisLaunch, Receipt, Round, Shown, copies_in, device_of, sendable_file, unread,
};
use crate::host::MAIN_TIMEOUT;
use crate::local_files::LocalFiles;

pub const LOCAL_FILE: &str = "lfile:";
const LEDGER: &str = "localFiles";

fn ledger_of(cx: &CycleContext, scope: &str) -> Ledger {
    cx.doc_extra(LEDGER)
        .and_then(|all| all.get(scope).cloned())
        .and_then(|saved| serde_json::from_value(saved).ok())
        .unwrap_or_default()
}

fn keep_ledger(cx: &CycleContext, scope: &str, ledger: &Ledger) {
    cx.edit_doc_extra(LEDGER, |all| match serde_json::to_value(ledger) {
        Ok(value) if !ledger.is_empty() => {
            all.insert(scope.to_owned(), value);
        }
        _ => {
            all.shift_remove(scope);
        }
    });
}

pub fn retired(cx: &CycleContext, scope: &str, round: &Round) -> bool {
    if round.close_owed {
        return false;
    }
    let owed = ledger_of(cx, scope).only_withdrawn();
    keep_ledger(cx, scope, &owed);
    owed.is_empty()
}

pub struct LocalFilesAdapter {
    cx: CycleContext,
    scope: String,
}

impl LocalFilesAdapter {
    pub fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        let scope = cx
            .doc
            .lock()
            .profiles
            .get(profile.as_str())
            .map(|link| crate::profile_scope(&link.sync_id))
            .unwrap_or_default();
        LocalFilesAdapter {
            cx: cx.clone(),
            scope,
        }
    }
}

impl Adapter for LocalFilesAdapter {
    fn prefix(&self) -> &str {
        LOCAL_FILE
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let values = ledger_of(&self.cx, &self.scope)
            .sent
            .into_values()
            .map(|sent| (format!("{LOCAL_FILE}{}", sent.blob), sent.record))
            .collect();
        let others: HashSet<String> = cx
            .base_keys(LOCAL_FILE)
            .into_iter()
            .filter(|key| {
                let value = cx.base(key).unwrap_or_default();
                let device = device_of(&value).unwrap_or_default();
                let removed = self
                    .cx
                    .app_records
                    .get(&format!("{DEVICE}{device}"))
                    .is_some_and(|record| record.v.is_null());
                device != self.cx.device_id && !removed
            })
            .collect();
        Some(Extraction::of(values).ignoring(move |key| others.contains(key)))
    }

    fn apply(
        &mut self,
        _visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        true
    }
}

fn files_of(state: &BrowserState, profile: &ProfileId) -> Shown {
    let members = pinned_members(state);
    let mine = |tab: &&Arc<Tab>| tab.profile_id == *profile;
    let cleaned = state
        .closed
        .cleaned_tabs
        .iter()
        .filter(|closed| closed.tab.profile_id == *profile)
        .map(|closed| closed.tab.url.as_str());
    Shown {
        shown: state
            .tabs
            .values()
            .filter(mine)
            .filter(|tab| regular_open_tab(state, tab, &members))
            .filter_map(|tab| sendable_file(&tab.url))
            .collect(),
        held: state
            .tabs
            .values()
            .filter(mine)
            .map(|tab| tab.url.as_str())
            .chain(cleaned)
            .filter_map(sendable_file)
            .collect(),
    }
}

fn say_too_large(cx: &CycleContext, profile: &ProfileId, name: &str) {
    let Some(window) = home_window(&cx.host.state(), profile) else {
        return;
    };
    let now = ardia_state::store::now_ms();
    let toast = Toast {
        id: ardia_state::windows::next_toast_id(),
        kind: ToastKind::Info,
        message: format!(
            "“{name}” Isn’t Synced\nFiles over 25 MB stay on this {}.",
            crate::COMPUTER
        ),
        action: None,
        icon: None,
        created_at: now,
        expires_at: Some(now + ardia_state::windows::TOAST_ACTION_MS),
    };
    let _ = cx.host.dispatch(Action::PushToast { window, toast });
}

fn takes_part(cx: &CycleContext, profile: &ProfileId, files: &LocalFiles) -> bool {
    files.vault.carries_files() && mode(cx, profile) == Mode::On
}

pub fn send(cx: &CycleContext, profile: &ProfileId, scope: &str, round: &mut Round, on: bool) {
    let mut ledger = ledger_of(cx, scope);
    let on = on && takes_part(cx, profile, &round.files);
    let state = cx.host.state();
    if on && !holds_open_tabs(&state, profile) {
        return;
    }
    let shown = if on {
        files_of(&state, profile)
    } else {
        Shown::default()
    };
    for name in ledger.send(round, scope, &cx.device_id, shown) {
        say_too_large(cx, profile, &name);
    }
    keep_ledger(cx, scope, &ledger);
}

fn open_copy(cx: &CycleContext, profile: &ProfileId, name: &str, url: &str, now: i64) -> bool {
    cx.host
        .update_state(|state| {
            let Some(home) =
                home_window(state, profile).filter(|_| holds_open_tabs(state, profile))
            else {
                return (None, false);
            };
            let id = new_tab_id();
            let mut tab = Tab::new(id.clone(), home.clone(), profile.clone(), url, now);
            tab.title = name.to_owned();
            tab.custom_title = Some(name.to_owned());
            tab.page = TabPage::IDLE;
            let mut next = state.clone();
            Arc::make_mut(&mut next.tabs).insert(id.clone(), Arc::new(tab));
            if let Some(window) = Arc::make_mut(&mut next.windows).get_mut(&home) {
                Arc::make_mut(window).tab_ids.push(id);
            }
            (Some(next), true)
        })
        .unwrap_or(false)
}

fn unread_copies(
    state: &BrowserState,
    profile: &ProfileId,
    ended: &BTreeMap<String, Receipt>,
) -> Vec<TabId> {
    let members = pinned_members(state);
    state
        .tabs
        .values()
        .filter(|tab| {
            tab.profile_id == *profile
                && regular_open_tab(state, tab, &members)
                && unread(tab, ended)
        })
        .map(|tab| tab.id.clone())
        .collect()
}

fn close_unread_copies(
    cx: &CycleContext,
    profile: &ProfileId,
    ended: &BTreeMap<String, Receipt>,
) -> bool {
    let (profile, ended) = (profile.clone(), ended.clone());
    let close = move |state: &BrowserState, dispatch: &dyn Fn(Action) -> bool| {
        let tabs = unread_copies(state, &profile, &ended);
        tabs.is_empty() || dispatch(Action::CloseTabsClosedElsewhere { tabs })
    };
    if !cx.host.has_main() {
        return close(&cx.host.state(), &|action| cx.host.dispatch(action).is_ok());
    }
    cx.host
        .on_main(MAIN_TIMEOUT, move |main| {
            close(&main.store().snapshot(), &|action| {
                main.dispatch_action(action).is_ok()
            })
        })
        .unwrap_or(false)
}

pub fn receive(
    cx: &CycleContext,
    profile: &ProfileId,
    scope: &str,
    round: &mut Round,
    synced: Option<&ScopeState>,
    on: bool,
) {
    round.close_owed = false;
    let Some(synced) = synced else {
        return;
    };
    let now = ardia_state::store::now_ms();
    let mut ledger = ledger_of(cx, scope);
    ledger.redeliver_unsaved(
        cx.memory.lock().slot::<OpenedThisLaunch>(LEDGER),
        &cx.host.state(),
    );
    let records = synced.visible(LOCAL_FILE);
    let key_of = |blob: &str| format!("{LOCAL_FILE}{blob}");
    let queued = ExtractContext::new(synced, 0);
    ledger.remove_withdrawn(&round.files, scope, |blob| {
        !records.contains_key(&key_of(blob)) && !queued.queued(&key_of(blob))
    });
    let ended = ledger.take_ended(|blob| records.contains_key(&key_of(blob)));
    if !ended.is_empty() && !close_unread_copies(cx, profile, &ended) {
        round.close_owed = true;
        ledger.received.extend(ended);
    }
    let state = cx.host.state();
    if on
        && synced.joined
        && takes_part(cx, profile, &round.files)
        && holds_open_tabs(&state, profile)
        && !cx.host.quitting()
    {
        let open = copies_in(state.tabs.values());
        let arrived = records
            .iter()
            .filter(|(_, value)| device_of(value) != Some(cx.device_id.as_str()))
            .filter_map(|(key, value)| Some((key.strip_prefix(LOCAL_FILE)?, value)));
        let settled = ledger.receive(round, scope, arrived, &open, |record, url| {
            open_copy(cx, profile, &record.name, url, now)
        });
        cx.memory
            .lock()
            .slot::<OpenedThisLaunch>(LEDGER)
            .note(settled, cx.host.store());
        if synced.pending == 0 && synced.damaged.is_empty() {
            let wanted: HashSet<String> = records
                .keys()
                .filter_map(|key| key.strip_prefix(LOCAL_FILE))
                .map(str::to_owned)
                .chain(ledger.sent.values().map(|sent| sent.blob.clone()))
                .collect();
            round.files.vault.remove_orphans(scope, &wanted);
        }
    }
    keep_ledger(cx, scope, &ledger);
    cx.view.refresh();
}
