use std::path::Path;

use super::*;

const MOST_KEPT_AFTER_A_FAILURE: usize = 64 * 1024 * 1024;

pub(super) type SavedList = (String, Vec<u8>);

struct Kept {
    ticket: u64,
    generation: u64,
    failed: bool,
    list: SavedList,
}

#[derive(Default)]
pub(super) struct Unwritten(HashMap<PathBuf, Kept>);

impl Unwritten {
    pub(super) fn keep(&mut self, file: &Path, ticket: u64, generation: u64, list: SavedList) {
        if self.0.get(file).is_some_and(|kept| kept.ticket > ticket) {
            return;
        }
        let kept = Kept {
            ticket,
            generation,
            failed: false,
            list,
        };
        self.0.insert(file.to_path_buf(), kept);
    }

    pub(super) fn settle(&mut self, file: &Path, ticket: u64, written: bool) {
        let Some(kept) = self.0.get_mut(file).filter(|kept| kept.ticket == ticket) else {
            return;
        };
        if written {
            self.0.remove(file);
            return;
        }
        kept.failed = true;
        while self.failed_bytes() > MOST_KEPT_AFTER_A_FAILURE {
            let failed = self.0.iter().filter(|(_, kept)| kept.failed);
            let Some(oldest) = failed.min_by_key(|(_, kept)| kept.ticket) else {
                return;
            };
            let oldest = oldest.0.clone();
            self.0.remove(&oldest);
        }
    }

    fn failed_bytes(&self) -> usize {
        let failed = self.0.values().filter(|kept| kept.failed);
        failed.map(|kept| kept.list.1.len()).sum()
    }

    pub(super) fn forget(&mut self, folder: &Path) {
        self.0.retain(|file, _| !file.starts_with(folder));
    }

    pub(super) fn list(&self, file: &Path, generation: u64) -> Option<SavedList> {
        let kept = self.0.get(file)?;
        (kept.generation == generation).then(|| kept.list.clone())
    }
}

pub(super) fn queue_save(save: HistorySave) {
    if let (Some(url), Ok(mut writes)) = (save.body["url"].as_str(), history_writes().lock()) {
        let list = (url.to_owned(), save.state.clone());
        let unwritten = &mut writes.unwritten;
        unwritten.keep(&save.file, save.ticket, save.generation, list);
    }
    queue_history(HistoryJob::Write(save));
}

pub(super) fn write_and_settle(save: HistorySave) -> std::io::Result<()> {
    let (file, ticket) = (save.file.clone(), save.ticket);
    let written = write_history(save);
    if let Ok(mut writes) = history_writes().lock() {
        writes.unwritten.settle(&file, ticket, written.is_ok());
    }
    written
}

pub(super) fn restorable_snapshot(folder: &Path, saved: &serde_json::Value) -> bool {
    let epoch = std::fs::read_to_string(history_marker(folder, "cleared")).ok();
    saved.get("version").and_then(serde_json::Value::as_i64) == Some(1)
        && epoch.is_none_or(|e| {
            saved.get("epoch").and_then(serde_json::Value::as_str) == Some(e.as_str())
        })
}

fn saved_in_a_cleared_range(folder: &Path, saved: std::time::SystemTime) -> bool {
    history_writes().lock().map_or(true, |writes| {
        writes.cleared_ranges.get(folder).is_some_and(|ranges| {
            ranges
                .iter()
                .any(|(from, cleared_at)| saved >= *from && saved < *cleared_at)
        })
    })
}

pub(super) fn saved_history(folder: &Path, tab: &TabId) -> Option<SavedList> {
    if history_marker(folder, "forgotten").exists() {
        return None;
    }
    let file = folder.join(text::hex_upper(tab.as_str()));
    let generation = history_generation(folder);
    let unwritten = history_writes()
        .lock()
        .ok()
        .and_then(|writes| writes.unwritten.list(&file, generation));
    if unwritten.is_some() {
        return unwritten;
    }
    let opened_file::Opened::File(handle, info) =
        opened_file::open(&file, opened_file::Links::Follow)
    else {
        return None;
    };
    if !info.is_file()
        || info
            .modified()
            .is_ok_and(|saved| saved_in_a_cleared_range(folder, saved))
    {
        return None;
    }
    let data = opened_file::read_limited(handle, 32 * 1024 * 1024)?;
    let saved = serde_json::from_slice::<serde_json::Value>(&data).ok()?;
    if !restorable_snapshot(folder, &saved) {
        return None;
    }
    let url = saved.get("url").and_then(serde_json::Value::as_str)?;
    let state = saved.get("state").and_then(serde_json::Value::as_str)?;
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(state)
        .ok()?;
    Some((url.to_owned(), bytes))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    fn list(name: u64) -> SavedList {
        (format!("https://{name}.example/"), vec![name as u8; 3])
    }

    #[test]
    fn a_waking_tab_gets_its_newest_list_in_every_order_of_saves_writes_failures_and_clears() {
        const STEPS: [&str; 4] = ["save", "write", "write fails", "clear"];
        const LENGTH: u32 = 8;
        let file = Path::new("/tabs/p1/TAB");
        for order in 0..STEPS.len().pow(LENGTH) {
            let mut unwritten = Unwritten::default();
            let mut queued: VecDeque<(u64, u64)> = VecDeque::new();
            let (mut disk, mut newest): (Option<SavedList>, Option<SavedList>) = (None, None);
            let (mut ticket, mut generation) = (0, 0);
            let mut left = order;
            for _ in 0..LENGTH {
                let step = STEPS[left % STEPS.len()];
                left /= STEPS.len();
                match step {
                    "save" => {
                        ticket += 1;
                        unwritten.keep(file, ticket, generation, list(ticket));
                        queued.push_back((ticket, generation));
                        newest = Some(list(ticket));
                    }
                    "clear" => {
                        generation += 1;
                        unwritten.forget(Path::new("/tabs/p1"));
                        disk = None;
                        newest = None;
                    }
                    _ => {
                        let Some((saved, from)) = queued.pop_front() else {
                            continue;
                        };
                        let fails = step == "write fails";
                        if !fails && from == generation {
                            disk = Some(list(saved));
                        }
                        unwritten.settle(file, saved, !fails);
                    }
                }
                let woken = unwritten.list(file, generation).or_else(|| disk.clone());
                assert_eq!(woken, newest, "order {order}, after {step}");
            }
        }
    }

    #[test]
    fn a_written_list_leaves_memory_and_failed_ones_are_bounded() {
        let mut unwritten = Unwritten::default();
        let file = |name: u64| PathBuf::from(format!("/tabs/p1/{name}"));
        unwritten.keep(&file(0), 1, 0, list(1));
        unwritten.settle(&file(0), 1, true);
        assert!(unwritten.0.is_empty());
        let big = MOST_KEPT_AFTER_A_FAILURE / 2;
        for name in 1..=3 {
            let state = (String::new(), vec![0; big]);
            unwritten.keep(&file(name), name, 0, state);
            unwritten.settle(&file(name), name, false);
        }
        let kept = |name| unwritten.list(&file(name), 0).is_some();
        assert_eq!([kept(1), kept(2), kept(3)], [false, true, true]);
    }
}
