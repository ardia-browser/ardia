use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionSaved {
    Written,
    Unchanged,
}

pub(super) fn save_dirty(
    dir: &DataDir,
    files: &mut SessionFiles,
    pin_guard: &mut PinGuard,
    revision: Option<u64>,
    state: &Arc<BrowserState>,
    dirty: Dirty,
    now: Millis,
) -> SaveOutcome {
    let mut failed = Dirty::default();
    let mut errors = Vec::new();
    let mut downloads_written = None;
    let mut pin_backup = PinBackupOutcome::None;
    let mut pin_backup_failed = false;
    let mut session_saved = None;
    let mut note = |ok: Result<(), String>, flag: Dirty| {
        if let Err(e) = ok {
            failed.set(flag);
            errors.push(e);
        }
    };
    if dirty.has(Dirty::SESSION) {
        note(
            files
                .note_profiles(&state.profiles, false)
                .map_err(|e| format!("unlisted profiles: {e}")),
            Dirty::SESSION,
        );
        let unchanged = revision.is_some() && pin_guard.saved_revision == revision;
        let prepared = if unchanged {
            Ok(PinBackupOutcome::None)
        } else {
            pin_guard.prepare(dir, state, now)
        };
        match prepared {
            Ok(outcome) => {
                pin_backup = outcome;
                let json = state.session_json();
                match files.write_session(&json, now) {
                    Ok(wrote) => {
                        session_saved = Some(if wrote {
                            SessionSaved::Written
                        } else {
                            SessionSaved::Unchanged
                        });
                        if !unchanged {
                            pin_guard.commit(Arc::clone(state));
                            pin_guard.saved_revision = revision;
                        }
                        note(
                            files
                                .note_profiles(&state.profiles, true)
                                .map_err(|e| format!("unlisted profiles: {e}")),
                            Dirty::SESSION,
                        );
                        #[cfg(test)]
                        fence_tests::pause_before_daily_backup(dir.root());
                        note(
                            files
                                .write_daily_backup(&json, now)
                                .map_err(|e| format!("session backup: {e}")),
                            Dirty::SESSION,
                        );
                    }
                    Err(e) => note(Err(format!("session: {e}")), Dirty::SESSION),
                }
            }
            Err(e) => {
                pin_backup_failed = true;
                note(Err(format!("pin backup: {e}")), Dirty::SESSION);
            }
        }
    }
    if dirty.has(Dirty::DOWNLOADS) {
        let kept = if files.downloads_aside {
            dir.keep_newest_aside(documents::DOWNLOADS, now)
                .map(|()| files.downloads_aside = false)
        } else {
            Ok(())
        };
        note(
            kept.and_then(|_| documents::save_downloads(dir, &state.downloads))
                .map(|written| downloads_written = written)
                .map_err(|e| format!("downloads: {e}")),
            Dirty::DOWNLOADS,
        );
    }
    if dirty.has(Dirty::BOOKMARKS) {
        note(
            documents::save_bookmarks(dir, state.bookmarks.iter().map(|(k, t)| (k, &**t)))
                .map(|_| ())
                .map_err(|e| format!("bookmarks: {e}")),
            Dirty::BOOKMARKS,
        );
    }
    if dirty.has(Dirty::AIR_TRAFFIC) {
        note(
            documents::save_air_traffic(dir, &state.air_traffic)
                .map(|_| ())
                .map_err(|e| format!("air traffic: {e}")),
            Dirty::AIR_TRAFFIC,
        );
    }
    if dirty.has(Dirty::TYPED_REDIRECTS) {
        note(
            documents::save_typed_redirects(dir, &state.typed_redirects)
                .map(|_| ())
                .map_err(|e| format!("typed redirects: {e}")),
            Dirty::TYPED_REDIRECTS,
        );
    }
    if dirty.has(Dirty::BOOSTS) {
        let outcome = match crate::boosts::save_boosts(dir, &state.boosts) {
            Ok(true) => Ok(()),
            Ok(false) => Err("boosts: newer file version on disk".into()),
            Err(e) => Err(format!("boosts: {e}")),
        };
        note(outcome, Dirty::BOOSTS);
    }
    let error = (!errors.is_empty()).then(|| errors.join("; "));
    SaveOutcome {
        failed,
        error,
        downloads_written,
        pin_backup,
        pin_backup_failed,
        session_saved,
    }
}
