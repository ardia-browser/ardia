use super::{CommandPanel, is_bookmarklet};
use crate::UiHost;
use ardia_state::omnibox::picks::ChosenRow;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::{Action, BrowserState, WindowId};

impl CommandPanel {
    pub(crate) fn note_pick(&mut self, chosen: Option<&Suggestion>) {
        self.picked = chosen
            .filter(|_| self.scope.is_none() && !self.typed.trim().is_empty())
            .filter(|row| !matches!(row, Suggestion::Calc { .. }))
            .map(|row| ChosenRow {
                text: self.typed.clone(),
                url: match row {
                    Suggestion::Page { url, .. } if !is_bookmarklet(url) => Some(url.clone()),
                    _ => None,
                },
            });
    }

    pub(crate) fn record_pick(&mut self, host: &dyn UiHost, state: &BrowserState, at: &WindowId) {
        if let Some(row) = self.picked.take() {
            host.dispatch(Action::RecordPick(Self::profile_of(state, at), row));
        }
    }
}
