use std::cmp::Reverse;
use std::collections::HashSet;

use state::history::History;
use state::sync_engine::canonical;
use state::sync_engine::scope::{ExtractContext, Extraction};

use super::{HISTORY, record_id};
use crate::store::codec::quoted_json_len;

pub(super) struct Budget {
    pub(super) remaining: u64,
    before_recovery: u64,
}

pub(super) fn cost(key: &str, json: &str) -> u64 {
    let journal_and_record = 2 * json.len() as u64;
    let base = quoted_json_len(json);
    let keys = 3 * quoted_json_len(key);
    let stamps_and_fields = 256;
    (journal_and_record + base + keys + stamps_and_fields).div_ceil(3) * 4
}

impl Budget {
    pub(super) fn new(room: u64) -> Self {
        Self {
            remaining: room,
            before_recovery: room,
        }
    }

    pub(super) fn limit(
        &mut self,
        extraction: &mut Extraction,
        cx: &ExtractContext,
        history: &History,
    ) -> Option<u64> {
        if !cx.has_overrides() {
            self.before_recovery = self.remaining;
        }
        let mut room = self.before_recovery;
        if room == u64::MAX {
            return None;
        }
        let mut changes = Vec::new();
        let mut total = 0u64;
        for (key, value) in &extraction.values {
            let json = canonical(value);
            if cx.base_json(key) == Some(json.as_str()) {
                continue;
            }
            let bytes = cost(key, &json);
            total = total.saturating_add(bytes);
            changes.push((key, bytes));
        }
        if total <= room {
            self.remaining = self.remaining.min(room - total);
            return None;
        }
        changes.sort_by_cached_key(|(key, _)| {
            let last = history
                .get(record_id(HISTORY, key))
                .map(|entry| entry.last_visit);
            (Reverse(last), *key)
        });
        let mut deferred = HashSet::new();
        let mut retry_at = u64::MAX;
        for (key, bytes) in changes {
            if bytes <= room {
                room -= bytes;
            } else {
                retry_at = retry_at.min(bytes);
                deferred.insert(key.clone());
            }
        }
        self.remaining = self.remaining.min(room);
        if let Some(replaced) = &extraction.replaced {
            for key in cx.base_keys(HISTORY) {
                if replaced(&key)
                    && let Some(entry) = history.get(record_id(HISTORY, &key))
                    && deferred.contains(&format!("{HISTORY}{}", entry.url))
                {
                    deferred.insert(key);
                }
            }
        }
        extraction.values.retain(|key, _| !deferred.contains(key));
        let ignore = extraction.ignore.take();
        extraction.ignore = Some(Box::new(move |key| {
            deferred.contains(key) || ignore.as_ref().is_some_and(|ignored| ignored(key))
        }));
        Some(retry_at)
    }
}
