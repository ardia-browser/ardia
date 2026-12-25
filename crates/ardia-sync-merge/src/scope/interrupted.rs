use super::parts::{Merged, merge_all};
use super::*;

pub(super) type Replaced = HashMap<String, Option<SyncRecord>>;

const MOST_INTERRUPTIONS: u32 = 3;

struct Before {
    skipped_oversized: IndexMap<String, String>,
    vv: BTreeMap<String, u64>,
    extra: BTreeMap<String, Vec<u64>>,
    files: IndexMap<String, FileMeta>,
    seen: BTreeMap<String, Millis>,
    retry_at: HashMap<String, Millis>,
}

impl ScopeRuntime {
    pub(super) fn keep_replaced(&mut self, key: &str, old: Option<SyncRecord>) {
        if let Some(replaced) = &mut self.replaced
            && !replaced.contains_key(key)
        {
            replaced.insert(key.to_owned(), old);
        }
    }
}

impl Before {
    fn of(state: &mut ScopeState) -> Before {
        state.runtime.replaced = Some(Replaced::new());
        Before {
            skipped_oversized: state.skipped_oversized.clone(),
            vv: state.vv.clone(),
            extra: state.extra.clone(),
            files: state.files.clone(),
            seen: state.seen.clone(),
            retry_at: state.runtime.retry_at.clone(),
        }
    }

    fn put_back(self, state: &mut ScopeState) {
        let replaced = state.runtime.replaced.take().unwrap_or_default();
        state
            .records
            .retain(|key, _| !matches!(replaced.get(key), Some(None)));
        for (key, old) in replaced {
            if let Some(old) = old {
                state.records.insert(key, old);
            }
        }
        state.skipped_oversized = self.skipped_oversized;
        state.vv = self.vv;
        state.extra = self.extra;
        state.files = self.files;
        state.seen = self.seen;
        state.runtime.retry_at = self.retry_at;
    }
}

pub(super) fn look(
    state: &ScopeState,
    transport: &dyn Transport,
    scope: &str,
    known: &dyn Fn(&FileMeta) -> bool,
) -> Result<Overview, TransportError> {
    let at_once = state.runtime.interruptions >= MOST_INTERRUPTIONS;
    if state.runtime.retry_at.is_empty() && state.files.values().all(known) {
        return if at_once {
            transport
                .read_known(scope, &state.files)
                .map(Overview::whole)
        } else {
            transport.overview_known(scope, &state.files)
        };
    }
    let files = state.files.iter().filter(|(_, file)| known(file));
    let ids = files.map(|(id, _)| id).chain(state.runtime.retry_at.keys());
    let ids: Vec<String> = ids.cloned().collect();
    if at_once {
        transport.read(scope, &ids).map(Overview::whole)
    } else {
        transport.overview(scope, &ids)
    }
}

pub(super) fn merge_or_undo(
    state: &mut ScopeState,
    clock: &mut Clock,
    transport: &dyn Transport,
    scope: &str,
    overview: Overview,
    now: Millis,
) -> Result<Merged, TransportError> {
    if overview.too_much_at_once.is_empty() {
        let merged = merge_all(state, clock, transport, scope, overview)?;
        state.runtime.interruptions = 0;
        return Ok(merged);
    }
    let backlog = overview.too_much_at_once.iter();
    let backlog: Vec<String> = backlog.map(|file| file.id().to_owned()).collect();
    let before = Before::of(state);
    let merged = merge_all(state, clock, transport, scope, overview);
    if merged.is_err() {
        before.put_back(state);
        state.runtime.interruptions += 1;
        for id in backlog {
            state.runtime.lost.entry(id).or_insert(now);
        }
    } else {
        state.runtime.replaced = None;
        state.runtime.interruptions = 0;
    }
    merged
}

impl ScopeState {
    pub fn waits_for_lost_files(&self) -> bool {
        !self.runtime.lost.is_empty()
    }

    pub(super) fn forget_found_files(
        &mut self,
        pending: &[String],
        unreadable: &[String],
        now: Millis,
        give_up: Millis,
    ) {
        if self.runtime.lost.is_empty() {
            return;
        }
        let missing: HashSet<&String> = pending.iter().chain(unreadable).collect();
        self.runtime.lost.retain(|id, since| {
            missing.contains(id) && (0..=give_up).contains(&now.saturating_sub(*since))
        });
    }
}

#[cfg(test)]
#[path = "interrupted_tests.rs"]
mod tests;
