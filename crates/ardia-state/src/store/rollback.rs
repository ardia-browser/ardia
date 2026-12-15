use crate::actions::ActionError;
use crate::ids::{TabId, WindowId};
use crate::windows::BrowserWindow;

use super::BrowserStore;

impl BrowserStore {
    pub fn return_moved_tab(
        &self,
        tab: &TabId,
        destination: &WindowId,
        source: &WindowId,
        previous: Option<&BrowserWindow>,
    ) -> Result<(), ActionError> {
        let now = (self.clock)();
        let previous = previous.filter(|window| &window.id == source);
        self.commit_if(
            |state| {
                state
                    .tabs
                    .get(tab)
                    .is_some_and(|t| &t.window_id == destination)
            },
            |state, ids| state.return_moved_tab(tab, source, previous, now, ids),
        )
        .map(|_| ())
    }
}
