use std::path::{Path, PathBuf};

use super::*;

pub fn copy_history(copy: &TabId, source: &TabId, profile: &str) {
    let Some(folder) = history_folder(profile) else {
        return;
    };
    let generation = history_generation(&folder);
    let live = with_page(source, |page| {
        let current = *page.delegate.ivars().profile.borrow() == profile
            && known_safety(&page.delegate, |s| {
                !s.private && s.history_generation == Some(generation)
            })
            .unwrap_or(false);
        current
            .then(|| page.delegate.web())
            .flatten()
            .and_then(|web| live_history(&web))
    })
    .flatten();
    let Some((url, state)) = live.or_else(|| saved_history(&folder, source)) else {
        return;
    };
    if state.len() > MAX_COPIED_HISTORY_BYTES {
        return;
    }
    let copied = CopiedHistory {
        source: source.clone(),
        taken: std::time::Instant::now(),
        profile: profile.to_owned(),
        generation,
        url,
        state,
    };
    COPIED_HISTORY.with(|copies| copies.borrow_mut().insert(copy.clone(), copied));
}

pub fn forget_tab_histories(tabs: &[(String, TabId)]) {
    let files: Vec<PathBuf> = tabs
        .iter()
        .filter_map(|(profile, tab)| {
            Some(history_folder(profile)?.join(text::hex_upper(tab.as_str())))
        })
        .collect();
    if files.is_empty() {
        return;
    }
    if let Ok(mut writes) = history_writes().lock() {
        for file in &files {
            writes.next_ticket += 1;
            let ticket = writes.next_ticket;
            writes.written.insert(file.clone(), ticket);
            writes.unwritten.forget(file);
        }
    }
    queue_history(HistoryJob::Forget(files));
}

fn forget_history_file(file: &Path) -> std::io::Result<()> {
    let unnamed =
        || std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a tab history file");
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(unnamed)?;
    let Some((parent, profile)) = history_parent(file.parent().ok_or_else(unnamed)?, false)?
    else {
        return Ok(());
    };
    let folder = match parent.folder_at(&profile) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        folder => folder?,
    };
    for name in [name.to_owned(), format!("{name}.partial")] {
        folder.remove(&name);
        if folder.entry(&name)?.is_some() {
            return Err(std::io::Error::other("a forgotten tab history file stayed"));
        }
    }
    Ok(())
}

pub(super) fn forget_history_files(files: Vec<PathBuf>) -> HistoryOutcome {
    for file in &files {
        if let Err(problem) = forget_history_file(file) {
            log::warn!("[webkit] a cleared closed tab's history is still on disk: {problem}");
        }
    }
    HistoryOutcome::Forgotten(files)
}
