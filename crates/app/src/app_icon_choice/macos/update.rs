use std::path::PathBuf;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use state::settled::Settled;

use super::bundle::writer;

pub(super) const COPY_WAIT: Duration = Duration::from_secs(1);

pub fn unfinished_saves() -> impl FnOnce(Instant) -> Settled + Send + 'static {
    let build = crate::app_icon_choice::changes_the_bundle()
        .then(crate::updater::installs_at_quit)
        .flatten();
    waited_for(build.and_then(|build| {
        let shown = crate::app_icon_choice::shown();
        started(move || copy_to_update(&build, shown))
    }))
}

pub(super) fn started(copy: impl FnOnce() + Send + 'static) -> Option<Receiver<()>> {
    let (done, copied) = sync_channel(1);
    let carried = crate::counted::carried();
    std::thread::Builder::new()
        .name("ardia-update-icon".into())
        .spawn(move || {
            let _counting = carried.enter();
            copy();
            let _ = done.send(());
        })
        .ok()
        .map(|_| copied)
}

pub(super) fn waited_for(
    copying: Option<Receiver<()>>,
) -> impl FnOnce(Instant) -> Settled + Send + 'static {
    move |deadline| {
        if let Some(copied) = copying {
            let left = deadline.saturating_duration_since(Instant::now());
            let _ = copied.recv_timeout(COPY_WAIT.min(left));
        }
        Settled::DONE
    }
}

fn copy_to_update(build: &str, shown: &str) {
    if let (Some(update), Some(writer)) = (waiting_update(build), writer()) {
        writer.carry_latest_to(&update, shown);
    }
}

fn waiting_update(build: &str) -> Option<PathBuf> {
    let bundle_id = crate::cli::main_bundle_id()?;
    let caches = crate::cli::prewarm_env_at_launch().caches?;
    crate::update_prewarm::staged_app_in(build, &bundle_id, &caches).map(|update| update.bundle)
}
