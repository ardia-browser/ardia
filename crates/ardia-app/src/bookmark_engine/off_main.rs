use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use crate::coordinator::AppCoordinator;

const TRY_AGAIN_AFTER: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 5_000 });

pub(super) async fn run_off_main<T: Send + 'static>(
    coordinator: &AppCoordinator,
    job: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    #[cfg(test)]
    {
        let mut bridge = coordinator.bridge.lock();
        if std::mem::take(&mut bridge.bookmark_sync.fail_next_offload) {
            return None;
        }
    }
    if !coordinator.has_spawner() {
        return Some(job());
    }
    let (tx, rx) = futures::channel::oneshot::channel();
    let slot = Arc::new(Mutex::new(Some((job, tx))));
    while !started(coordinator, &slot) {
        let waited = crate::counted::sleep_under("bookmark worker", TRY_AGAIN_AFTER).await;
        if waited.is_err() || coordinator.is_shutting_down() {
            log::warn!("[bookmarks] no thread could start for the bookmarks");
            return None;
        }
    }
    rx.await.ok()
}

type Slot<T, J> = Arc<Mutex<Option<(J, futures::channel::oneshot::Sender<T>)>>>;

fn started<T, J>(coordinator: &AppCoordinator, slot: &Slot<T, J>) -> bool
where
    T: Send + 'static,
    J: FnOnce() -> T + Send + 'static,
{
    #[cfg(test)]
    {
        let refusals = &mut coordinator.bridge.lock().bookmark_sync.refuse_threads;
        if *refusals > 0 {
            *refusals -= 1;
            return false;
        }
    }
    let (slot, wake) = (Arc::clone(slot), coordinator.weak());
    crate::counted::utility_under("ardia-bookmarks", crate::counted::token(), move || {
        let taken = slot.lock().take();
        if let Some((job, tx)) = taken {
            let _ = tx.send(job());
            if let Some(coordinator) = wake.upgrade() {
                coordinator.wake();
            }
        }
    })
    .is_ok()
}
