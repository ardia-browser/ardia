use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_state::actions::Action;
use ardia_state::model::{PageKind, TabPage};
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState,
};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_state::tabs::Tab;
use ardia_state::windows::{Toast, ToastKind};
use ardia_state::{BrowserState, ProfileId, TabId};
use ardia_sync_protocol::local_files::FileRecord;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::pinned::open_tabs::{Mode, holds_open_tabs, mode, regular_open_tab};
use super::pinned::{home_window, new_tab_id, pinned_members};
use super::{AdapterMemory, CycleContext, DEVICE};
use crate::host::MAIN_TIMEOUT;
use crate::local_files::{CACHE_FOLDER, LocalFiles, Received, Refusal, blobs_in_use, cached_blob};

pub const LOCAL_FILE: &str = "lfile:";
const LEDGER: &str = "localFiles";
const TURN: &str = "localFiles:turn";
const DELIVERED: &str = "deliveredBySync";
const MOST_FILES: usize = 20;
const MOST_PER_CYCLE: usize = 4;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Ledger {
    sent: BTreeMap<String, Sent>,
    withdrawn: BTreeSet<String>,
    refused: BTreeSet<String>,
    received: BTreeMap<String, Receipt>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Receipt {
    saved: bool,
}

#[derive(Default)]
struct OpenedThisLaunch(HashMap<String, Arc<AtomicBool>>);

#[derive(Default)]
struct TriedInVain(Vec<String>);

#[derive(Default)]
struct Turn(usize);

pub struct Round<'a> {
    files: LocalFiles<'a>,
    sends: usize,
    copies: usize,
    close_owed: bool,
}

impl<'a> Round<'a> {
    pub fn new(files: LocalFiles<'a>) -> Round<'a> {
        Round {
            files,
            sends: MOST_PER_CYCLE,
            copies: MOST_PER_CYCLE,
            close_owed: false,
        }
    }
}

pub fn order_profiles<T>(memory: &Mutex<AdapterMemory>, profiles: &mut [T]) {
    let turn = memory.lock().slot::<Turn>(TURN).0;
    profiles.rotate_left(turn.checked_rem(profiles.len()).unwrap_or(0));
}

pub fn end_round(memory: &Mutex<AdapterMemory>, round: &Round) {
    if round.sends == 0 || round.copies == 0 {
        let mut memory = memory.lock();
        let turn = &mut memory.slot::<Turn>(TURN).0;
        *turn = turn.wrapping_add(1);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Sent {
    blob: String,
    record: Value,
}

fn ledger_of(cx: &CycleContext, scope: &str) -> Ledger {
    cx.doc_extra(LEDGER)
        .and_then(|all| all.get(scope).cloned())
        .and_then(|saved| serde_json::from_value(saved).ok())
        .unwrap_or_default()
}

fn keep_ledger(cx: &CycleContext, scope: &str, ledger: &Ledger) {
    cx.edit_doc_extra(LEDGER, |all| {
        let empty = ledger.sent.is_empty()
            && ledger.withdrawn.is_empty()
            && ledger.refused.is_empty()
            && ledger.received.is_empty();
        match serde_json::to_value(ledger) {
            Ok(value) if !empty => {
                all.insert(scope.to_owned(), value);
            }
            _ => {
                all.shift_remove(scope);
            }
        }
    });
}

pub fn retired(cx: &CycleContext, scope: &str, round: &Round) -> bool {
    if round.close_owed {
        return false;
    }
    let owed = Ledger {
        withdrawn: ledger_of(cx, scope).withdrawn,
        ..Ledger::default()
    };
    keep_ledger(cx, scope, &owed);
    owed.withdrawn.is_empty()
}

fn to_value(record: &FileRecord, device: &str) -> Value {
    json!({
        "n": record.name,
        "k": record.kind.extension(),
        "s": record.size,
        "h": record.sha256,
        "d": device,
    })
}

fn device_of(value: &Value) -> Option<&str> {
    value.get("d").and_then(Value::as_str)
}

fn file_record(key: &str, value: &Value) -> Option<FileRecord> {
    let text = |field: &str| value.get(field).and_then(Value::as_str);
    FileRecord::checked(
        text("n")?,
        text("k")?,
        value.get("s")?.as_u64()?,
        text("h")?,
        key.strip_prefix(LOCAL_FILE)?,
    )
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

fn sendable_file(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(url).ok().filter(|u| u.scheme() == "file")?;
    parsed.set_fragment(None);
    parsed.set_query(None);
    let plain = String::from(parsed);
    cached_blob(&plain).is_none().then_some(plain)
}

struct Files {
    shown: BTreeSet<String>,
    held: HashSet<String>,
}

fn files_of(state: &BrowserState, profile: &ProfileId) -> Files {
    let members = pinned_members(state);
    let mine = |tab: &&Arc<Tab>| tab.profile_id == *profile;
    let cleaned = state
        .closed
        .cleaned_tabs
        .iter()
        .filter(|closed| closed.tab.profile_id == *profile)
        .map(|closed| closed.tab.url.as_str());
    Files {
        shown: state
            .tabs
            .values()
            .filter(mine)
            .filter(|tab| tab.opened_here() && regular_open_tab(state, tab, &members))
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

fn tried_in_vain(cx: &CycleContext, slot: &str) -> Vec<String> {
    let mut memory = cx.memory.lock();
    std::mem::take(&mut memory.slot::<TriedInVain>(slot).0)
}

fn keep_tried_in_vain(cx: &CycleContext, slot: &str, tried: Vec<String>) {
    cx.memory.lock().slot::<TriedInVain>(slot).0 = tried;
}

pub fn send(cx: &CycleContext, profile: &ProfileId, scope: &str, round: &mut Round, on: bool) {
    let Round { files, sends, .. } = round;
    let mut ledger = ledger_of(cx, scope);
    let on = on && takes_part(cx, profile, files);
    let state = cx.host.state();
    if on && !holds_open_tabs(&state, profile) {
        return;
    }
    let Files { shown, held } = if on {
        files_of(&state, profile)
    } else {
        Files {
            shown: BTreeSet::new(),
            held: HashSet::new(),
        }
    };
    let present = (!ledger.sent.is_empty())
        .then(|| files.vault.blob_ids(scope))
        .flatten();
    let (kept, gone): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut ledger.sent)
        .into_iter()
        .partition(|(url, sent)| {
            held.contains(url)
                && present
                    .as_ref()
                    .is_none_or(|present| present.contains(&sent.blob))
        });
    ledger.sent = kept;
    ledger
        .withdrawn
        .extend(gone.into_values().map(|sent| sent.blob));
    ledger.refused.retain(|url| held.contains(url));
    let unsent_slot = format!("{LEDGER}:unsent:{scope}");
    let mut unsent = tried_in_vain(cx, &unsent_slot);
    unsent.retain(|url| shown.contains(url) && !ledger.sent.contains_key(url));
    let mut waiting: Vec<String> = shown
        .into_iter()
        .filter(|url| !ledger.sent.contains_key(url) && !ledger.refused.contains(url))
        .collect();
    waiting.sort_by_key(|url| unsent.iter().position(|tried| tried == url));
    for url in waiting {
        if *sends == 0 || ledger.sent.len() >= MOST_FILES {
            break;
        }
        match files.send(scope, &url) {
            Ok(record) => {
                *sends -= 1;
                ardia_telemetry::counts::count("sync_files_sent");
                let sent = Sent {
                    blob: record.blob.clone(),
                    record: to_value(&record, &cx.device_id),
                };
                ledger.sent.insert(url, sent);
            }
            Err(Refusal::TryLater) => {}
            Err(Refusal::NotWritten) => {
                *sends -= 1;
                unsent.retain(|tried| *tried != url);
                unsent.push(url);
            }
            Err(refusal) => {
                *sends -= 1;
                ardia_telemetry::counts::count("sync_files_kept_here");
                if let Refusal::TooLarge(name) = refusal {
                    say_too_large(cx, profile, &name);
                }
                ledger.refused.insert(url);
            }
        }
    }
    keep_tried_in_vain(cx, &unsent_slot, unsent);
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
            tab.extra.insert(DELIVERED.to_owned(), Value::Bool(true));
            let mut next = state.clone();
            Arc::make_mut(&mut next.tabs).insert(id.clone(), Arc::new(tab));
            if let Some(window) = Arc::make_mut(&mut next.windows).get_mut(&home) {
                Arc::make_mut(window).tab_ids.push(id);
            }
            (Some(next), true)
        })
        .unwrap_or(false)
}

fn redeliver_unsaved(cx: &CycleContext, ledger: &mut Ledger) {
    let mut memory = cx.memory.lock();
    let opened = &memory.slot::<OpenedThisLaunch>(LEDGER).0;
    let kept = blobs_in_use(&cx.host.state());
    ledger.received.retain(|blob, receipt| {
        let in_use = kept.contains(blob);
        let this_launch = opened.get(blob);
        receipt.saved |= match this_launch {
            Some(saved) => saved.load(Ordering::Acquire) || !in_use,
            None => in_use,
        };
        receipt.saved || this_launch.is_some()
    });
}

fn note_opened(cx: &CycleContext, blobs: Vec<String>) {
    if blobs.is_empty() {
        return;
    }
    let saved = Arc::new(AtomicBool::new(false));
    let told = saved.clone();
    cx.host.store().when_session_saved(move |landed| {
        told.fetch_or(landed, Ordering::AcqRel);
    });
    let mut memory = cx.memory.lock();
    let opened = &mut memory.slot::<OpenedThisLaunch>(LEDGER).0;
    opened.extend(blobs.into_iter().map(|blob| (blob, saved.clone())));
}

fn never_opened(tab: &Tab) -> bool {
    tab.extra.contains_key(DELIVERED) && tab.last_active_at == tab.created_at
}

fn unread_copies<'a>(
    state: &'a BrowserState,
    profile: &'a ProfileId,
) -> impl Iterator<Item = (String, &'a Tab)> {
    let members = pinned_members(state);
    state
        .tabs
        .values()
        .filter(move |tab| {
            tab.profile_id == *profile
                && matches!(tab.page.kind, PageKind::Idle | PageKind::Asleep)
                && regular_open_tab(state, tab, &members)
                && never_opened(tab)
        })
        .filter_map(|tab| Some((cached_blob(&tab.url)?, &**tab)))
}

fn close_unread_copies(
    cx: &CycleContext,
    profile: &ProfileId,
    ended: &BTreeMap<String, Receipt>,
) -> bool {
    let (profile, ended) = (profile.clone(), ended.clone());
    let close = move |state: &BrowserState, dispatch: &dyn Fn(Action) -> bool| {
        let tabs: Vec<TabId> = unread_copies(state, &profile)
            .filter(|(blob, _)| ended.contains_key(blob))
            .map(|(_, tab)| tab.id.clone())
            .collect();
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
    let Round {
        files,
        copies,
        close_owed,
        ..
    } = round;
    *close_owed = false;
    let Some(synced) = synced else {
        return;
    };
    let now = ardia_state::store::now_ms();
    let mut ledger = ledger_of(cx, scope);
    redeliver_unsaved(cx, &mut ledger);
    let records = synced.visible(LOCAL_FILE);
    let live: HashSet<&str> = records
        .keys()
        .filter_map(|key| key.strip_prefix(LOCAL_FILE))
        .collect();
    let queued = ExtractContext::new(synced, 0);
    let settled: Vec<String> = ledger
        .withdrawn
        .iter()
        .filter(|blob| {
            !live.contains(blob.as_str()) && !queued.queued(&format!("{LOCAL_FILE}{blob}"))
        })
        .cloned()
        .collect();
    if !settled.is_empty() && files.vault.remove_blobs(scope, &settled).is_ok() {
        ledger.withdrawn.retain(|blob| !settled.contains(blob));
    }
    let (kept, mut ended): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut ledger.received)
        .into_iter()
        .partition(|(blob, _)| live.contains(blob.as_str()));
    ledger.received = kept;
    if synced.joined && synced.pending == 0 && synced.damaged.is_empty() {
        let folder = format!("/{CACHE_FOLDER}/{}/", files.vault.blob_folder_name(scope));
        let state = cx.host.state();
        ended.extend(
            unread_copies(&state, profile)
                .filter(|(blob, tab)| !live.contains(blob.as_str()) && tab.url.contains(&folder))
                .map(|(blob, _)| (blob, Receipt::default())),
        );
    }
    if !ended.is_empty() && !close_unread_copies(cx, profile, &ended) {
        *close_owed = true;
        ledger.received.extend(ended);
    }
    let state = cx.host.state();
    if on
        && synced.joined
        && takes_part(cx, profile, files)
        && holds_open_tabs(&state, profile)
        && !cx.host.quitting()
    {
        let open: HashSet<String> = state
            .tabs
            .values()
            .filter_map(|tab| cached_blob(&tab.url))
            .collect();
        let mut arrived: Vec<FileRecord> = records
            .iter()
            .filter(|(_, value)| device_of(value) != Some(cx.device_id.as_str()))
            .filter_map(|(key, value)| file_record(key, value))
            .filter(|record| !ledger.received.contains_key(&record.blob))
            .collect();
        let vain_slot = format!("{LEDGER}:unopened:{scope}");
        let mut in_vain = tried_in_vain(cx, &vain_slot);
        in_vain.retain(|blob| live.contains(blob.as_str()));
        arrived.sort_by_key(|record| in_vain.iter().position(|blob| *blob == record.blob));
        let mut settled = Vec::new();
        for record in arrived {
            if *copies == 0 {
                break;
            }
            let sent_here = ledger
                .sent
                .values()
                .any(|sent| sent.record.get("h").and_then(Value::as_str) == Some(&record.sha256));
            let mut refused = sent_here;
            let already_open = open.contains(&record.blob);
            let mut tried = true;
            let done = sent_here
                || already_open
                || match files.receive(scope, &record) {
                    Received::Here(url) => {
                        let opened = open_copy(cx, profile, &record.name, &url, now);
                        if opened {
                            ardia_telemetry::counts::count("sync_files_opened");
                        }
                        opened
                    }
                    Received::ReadInVain => false,
                    Received::Waiting => {
                        tried = false;
                        false
                    }
                    Received::Refused => {
                        ardia_telemetry::counts::count("sync_files_refused");
                        refused = true;
                        true
                    }
                };
            *copies -= usize::from(tried);
            if done {
                settled.push(record.blob.clone());
                let receipt = Receipt { saved: refused };
                ledger.received.insert(record.blob, receipt);
            } else if tried {
                in_vain.retain(|blob| *blob != record.blob);
                in_vain.push(record.blob);
            }
        }
        keep_tried_in_vain(cx, &vain_slot, in_vain);
        note_opened(cx, settled);
        if synced.pending == 0 && synced.damaged.is_empty() {
            let wanted: HashSet<String> = live
                .iter()
                .map(|blob| (*blob).to_owned())
                .chain(ledger.sent.values().map(|sent| sent.blob.clone()))
                .collect();
            files.vault.remove_orphans(scope, &wanted);
        }
    }
    keep_ledger(cx, scope, &ledger);
    cx.view.refresh();
}
