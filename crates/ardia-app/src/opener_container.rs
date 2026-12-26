use ardia_state::TabId;
use ardia_state::actions::Action;

use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn give_opener_container(&self, tab: &TabId, opener: Option<&TabId>) {
        let state = self.store.snapshot();
        let placeholder = state.tab(tab.as_str());
        let container = opener
            .and_then(|opener| state.tab(opener.as_str()))
            .filter(|opener| placeholder.is_some_and(|p| p.profile_id == opener.profile_id))
            .and_then(|opener| opener.container_id.clone());
        if placeholder.is_some_and(|p| p.container_id != container)
            && let Err(problem) = self.store.dispatch(Action::MoveTabToContainer {
                tab: tab.clone(),
                container,
            })
        {
            log::warn!("{tab} can't take its opener's container: {problem}");
        }
    }
}
