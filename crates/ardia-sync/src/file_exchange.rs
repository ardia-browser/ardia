use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_state::model::PageKind;
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, BrowserStore};
use ardia_sync_protocol::local_files::FileRecord;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::local_files::{LocalFiles, Received, Refusal, blobs_in_use, cached_blob};

const MOST_FILES: usize = 20;
const MOST_PER_CYCLE: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    pub sent: BTreeMap<String, Sent>,
    withdrawn: BTreeSet<String>,
    refused: BTreeSet<String>,
    pub received: BTreeMap<String, Receipt>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Receipt {
    saved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub blob: String,
    pub record: Value,
}

#[derive(Default)]
pub struct OpenedThisLaunch(HashMap<String, Arc<AtomicBool>>);

pub struct Round<'a> {
    pub files: LocalFiles<'a>,
    pub close_owed: bool,
    sends: usize,
    copies: usize,
}

impl<'a> Round<'a> {
    pub fn new(files: LocalFiles<'a>) -> Round<'a> {
        Round {
            files,
            close_owed: false,
            sends: MOST_PER_CYCLE,
            copies: MOST_PER_CYCLE,
        }
    }
}

#[derive(Default)]
pub struct Shown {
    pub shown: BTreeSet<String>,
    pub held: HashSet<String>,
}

pub fn to_value(record: &FileRecord, device: &str) -> Value {
    json!({
        "n": record.name,
        "k": record.kind.extension(),
        "s": record.size,
        "h": record.sha256,
        "d": device,
    })
}

pub fn device_of(value: &Value) -> Option<&str> {
    value.get("d").and_then(Value::as_str)
}

fn file_record(blob: &str, value: &Value) -> Option<FileRecord> {
    let text = |field: &str| value.get(field).and_then(Value::as_str);
    FileRecord::checked(
        text("n")?,
        text("k")?,
        value.get("s")?.as_u64()?,
        text("h")?,
        blob,
    )
}

pub fn sendable_file(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(url).ok().filter(|u| u.scheme() == "file")?;
    parsed.set_fragment(None);
    parsed.set_query(None);
    let plain = String::from(parsed);
    cached_blob(&plain).is_none().then_some(plain)
}

pub fn unread(tab: &Tab, ended: &BTreeMap<String, Receipt>) -> bool {
    matches!(tab.page.kind, PageKind::Idle | PageKind::Asleep)
        && tab.last_active_at == tab.created_at
        && cached_blob(&tab.url).is_some_and(|blob| ended.contains_key(&blob))
}

impl Ledger {
    pub fn only_withdrawn(self) -> Ledger {
        Ledger {
            withdrawn: self.withdrawn,
            ..Ledger::default()
        }
    }

    pub fn owns(&self, blob: &str) -> bool {
        self.withdrawn.contains(blob) || self.sent.values().any(|sent| sent.blob == blob)
    }

    pub fn withdrawn(&self) -> Vec<String> {
        self.withdrawn.iter().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        *self == Ledger::default()
    }

    pub fn redeliver_unsaved(&mut self, opened: &OpenedThisLaunch, state: &BrowserState) {
        let kept = blobs_in_use(state);
        self.received.retain(|blob, receipt| {
            let in_use = kept.contains(blob);
            let this_launch = opened.0.get(blob);
            receipt.saved |= match this_launch {
                Some(saved) => saved.load(Ordering::Acquire) || !in_use,
                None => in_use,
            };
            receipt.saved || this_launch.is_some()
        });
    }

    pub fn take_ended(&mut self, live: impl Fn(&str) -> bool) -> BTreeMap<String, Receipt> {
        let (kept, ended) = std::mem::take(&mut self.received)
            .into_iter()
            .partition(|(blob, _)| live(blob));
        self.received = kept;
        ended
    }

    pub fn remove_withdrawn(
        &mut self,
        files: &LocalFiles,
        scope: &str,
        gone: impl Fn(&str) -> bool,
    ) {
        let settled: Vec<String> = self.withdrawn.iter().filter(|b| gone(b)).cloned().collect();
        if !settled.is_empty() && files.vault.remove_blobs(scope, &settled).is_ok() {
            self.withdrawn.retain(|blob| !settled.contains(blob));
        }
    }

    pub fn send(
        &mut self,
        round: &mut Round,
        scope: &str,
        device: &str,
        Shown { shown, held }: Shown,
    ) -> Vec<String> {
        let Round { files, sends, .. } = round;
        let present = (!self.sent.is_empty())
            .then(|| files.vault.blob_ids(scope))
            .flatten();
        let (kept, gone): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut self.sent)
            .into_iter()
            .partition(|(url, sent)| {
                held.contains(url)
                    && present
                        .as_ref()
                        .is_none_or(|present| present.contains(&sent.blob))
            });
        self.sent = kept;
        self.withdrawn
            .extend(gone.into_values().map(|sent| sent.blob));
        self.refused.retain(|url| held.contains(url));
        let mut too_large = Vec::new();
        for url in shown {
            if self.sent.contains_key(&url) || self.refused.contains(&url) {
                continue;
            }
            if *sends == 0 || self.sent.len() >= MOST_FILES {
                break;
            }
            match files.send(scope, &url) {
                Ok(record) => {
                    *sends -= 1;
                    ardia_telemetry::counts::count("sync_files_sent");
                    let sent = Sent {
                        blob: record.blob.clone(),
                        record: to_value(&record, device),
                    };
                    self.sent.insert(url, sent);
                }
                Err(Refusal::TryLater) => {}
                Err(Refusal::NotWritten) => *sends -= 1,
                Err(refusal) => {
                    *sends -= 1;
                    ardia_telemetry::counts::count("sync_files_kept_here");
                    if let Refusal::TooLarge(name) = refusal {
                        too_large.push(name);
                    }
                    self.refused.insert(url);
                }
            }
        }
        too_large
    }

    pub fn receive<'a>(
        &mut self,
        round: &mut Round,
        scope: &str,
        records: impl Iterator<Item = (&'a str, &'a Value)>,
        open: &HashSet<String>,
        mut open_copy: impl FnMut(&FileRecord, &str) -> bool,
    ) -> Vec<String> {
        let Round { files, copies, .. } = round;
        let mut settled = Vec::new();
        for record in records.filter_map(|(blob, value)| file_record(blob, value)) {
            if self.received.contains_key(&record.blob) {
                continue;
            }
            if *copies == 0 {
                break;
            }
            let sent_here = self
                .sent
                .values()
                .any(|sent| sent.record.get("h").and_then(Value::as_str) == Some(&record.sha256));
            let already_open = open.contains(&record.blob);
            let mut refused = sent_here;
            let done = sent_here
                || already_open
                || match files.receive(scope, &record) {
                    Received::Here(url) => {
                        let opened = open_copy(&record, &url);
                        if opened {
                            ardia_telemetry::counts::count("sync_files_opened");
                        }
                        opened
                    }
                    Received::Waiting => false,
                    Received::Refused => {
                        ardia_telemetry::counts::count("sync_files_refused");
                        refused = true;
                        true
                    }
                };
            if done {
                let receipt = Receipt { saved: refused };
                *copies -= 1;
                settled.push(record.blob.clone());
                self.received.insert(record.blob, receipt);
            }
        }
        settled
    }
}

pub fn copies_in<'a>(tabs: impl Iterator<Item = &'a Arc<Tab>>) -> HashSet<String> {
    tabs.filter_map(|tab| cached_blob(&tab.url)).collect()
}

impl OpenedThisLaunch {
    pub fn note(&mut self, blobs: Vec<String>, store: &BrowserStore) {
        if blobs.is_empty() {
            return;
        }
        let saved = Arc::new(AtomicBool::new(false));
        let told = saved.clone();
        store.when_session_saved(move |landed| {
            told.fetch_or(landed, Ordering::AcqRel);
        });
        self.0
            .extend(blobs.into_iter().map(|blob| (blob, saved.clone())));
    }
}
