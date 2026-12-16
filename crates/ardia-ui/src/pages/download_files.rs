use std::cell::RefCell;
use std::collections::HashMap;

use ardia_state::DownloadId;
use ardia_state::downloads::{Download, DownloadList, DownloadState, FileIdentity, TrashRequest};
use gpui::App;

#[derive(Clone, Copy, Default)]
struct FileCheck {
    found: Option<bool>,
    stale: bool,
    probing: bool,
    asked: u64,
}

impl FileCheck {
    fn ask(&mut self) -> u64 {
        self.stale = false;
        self.probing = true;
        self.asked += 1;
        self.asked
    }
}

type Probe = (String, u64);

thread_local! {
    static EXISTS: RefCell<HashMap<String, FileCheck>> = RefCell::new(HashMap::new());
    static WAITING: RefCell<Vec<Probe>> = const { RefCell::new(Vec::new()) };
    static FINISHED: RefCell<Vec<(DownloadId, String)>> = const { RefCell::new(Vec::new()) };
}

pub fn recheck_files() {
    EXISTS.with(|cell| {
        for check in cell.borrow_mut().values_mut() {
            check.stale = true;
        }
    });
    crate::primitives::file_drag::forget_verdicts();
}

pub(super) fn recheck_when_finished_changed(list: &DownloadList) {
    let finished: Vec<(DownloadId, String)> = list
        .items()
        .iter()
        .filter(|download| download.state == DownloadState::Finished)
        .map(|download| (download.id.clone(), download.path.clone()))
        .collect();
    let changed = FINISHED.with(|cell| {
        let mut known = cell.borrow_mut();
        let changed = *known != finished;
        if changed {
            *known = finished;
        }
        changed
    });
    if changed {
        recheck_files();
    }
}

pub fn recheck_file(path: &str) {
    EXISTS.with(|cell| {
        if let Some(check) = cell.borrow_mut().get_mut(path) {
            check.stale = true;
        }
    });
    crate::primitives::file_drag::forget_verdict(std::path::Path::new(path));
}

pub fn file_exists(download: &Download) -> bool {
    download.state != DownloadState::Finished
        || (!download.path.is_empty() && known_file(download) != Some(false))
}

pub(super) fn known_file(download: &Download) -> Option<bool> {
    if download.state != DownloadState::Finished || download.path.is_empty() {
        return None;
    }
    EXISTS.with(|cell| {
        let mut checks = cell.borrow_mut();
        if !checks.contains_key(&download.path) {
            checks.insert(
                download.path.clone(),
                FileCheck {
                    stale: true,
                    ..FileCheck::default()
                },
            );
        }
        let check = checks.get_mut(&download.path)?;
        if check.stale && !check.probing {
            let asked = check.ask();
            WAITING.with(|waiting| waiting.borrow_mut().push((download.path.clone(), asked)));
        }
        check.found
    })
}

fn file_found(path: &str) -> bool {
    FileIdentity::of(path).is_some()
}

fn settle_probes(found: Vec<(Probe, bool)>) -> bool {
    EXISTS.with(|cell| {
        let mut checks = cell.borrow_mut();
        let mut changed = false;
        for ((path, asked), present) in found {
            let Some(check) = checks.get_mut(&path) else {
                continue;
            };
            if check.asked != asked {
                continue;
            }
            changed |= check.found.unwrap_or(true) != present;
            check.found = Some(present);
            if check.stale {
                let again = check.ask();
                WAITING.with(|waiting| waiting.borrow_mut().push((path, again)));
            } else {
                check.probing = false;
            }
        }
        changed
    })
}

fn take_waiting_probes() -> Vec<Probe> {
    WAITING.with(|waiting| std::mem::take(&mut *waiting.borrow_mut()))
}

fn run_probes(waiting: Vec<Probe>) -> Vec<(Probe, bool)> {
    waiting
        .into_iter()
        .map(|probe| {
            let present = file_found(&probe.0);
            (probe, present)
        })
        .collect()
}

pub fn probe_files_after_draw(cx: &mut App) {
    cx.defer(probe_waiting_files);
}

fn probe_waiting_files(cx: &mut App) {
    let waiting = take_waiting_probes();
    if waiting.is_empty() {
        return;
    }
    let probe = cx
        .background_executor()
        .spawn(async move { run_probes(waiting) });
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let changed = settle_probes(probe.await);
        cx.update(|cx| {
            if changed {
                cx.refresh_windows();
            }
            probe_waiting_files(cx);
        });
    })
    .detach();
}

pub fn after_file_probe(download: &Download, cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    crate::primitives::file_drag::forget_verdict(std::path::Path::new(&download.path));
    if download.state != DownloadState::Finished || download.path.is_empty() {
        then(cx);
        return;
    }
    let path = download.path.clone();
    let asked = EXISTS.with(|cell| cell.borrow_mut().entry(path.clone()).or_default().ask());
    let probe = cx
        .background_executor()
        .spawn(async move { run_probes(vec![(path, asked)]) });
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let changed = settle_probes(probe.await);
        cx.update(|cx| {
            if changed {
                cx.refresh_windows();
            }
            probe_waiting_files(cx);
            then(cx);
        });
    })
    .detach();
}

#[cfg(test)]
pub(crate) fn settle_file_probes_now() {
    settle_probes(run_probes(take_waiting_probes()));
}

pub fn trash_request(download: &Download) -> Option<TrashRequest> {
    (download.state == DownloadState::Finished
        && !download.path.is_empty()
        && file_exists(download))
    .then(|| TrashRequest {
        download: download.clone(),
    })
}
