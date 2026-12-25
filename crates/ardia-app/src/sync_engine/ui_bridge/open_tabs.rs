use ardia_state::ProfileId;

use super::{running, status};
use crate::coordinator::AppCoordinator;

pub(crate) fn open_tabs_sync(coordinator: &AppCoordinator) -> impl Fn(&ProfileId) -> bool {
    let status = status(coordinator);
    let runs = running(coordinator).is_some();
    let unread = !runs && (!status.loaded || !status.enabled && !status.errors.is_empty());
    let failed = !status.enabled && status.engine.state != ardia_ui::sync_api::SyncState::Off;
    let chosen = status.data_types.get("tabs").copied();
    let tabs = status.enabled && chosen.unwrap_or(status.joining);
    move |profile| {
        let mut links = status.profiles.iter();
        let link = links.find(|link| link.profile_id == *profile);
        unread || failed || tabs && link.map_or(status.joining, |link| link.enabled)
    }
}
