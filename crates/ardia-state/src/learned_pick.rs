use crate::ids::ProfileId;
use crate::omnibox::Millis;
use crate::omnibox::picks::LearnedPick;
use crate::state::BrowserState;

impl BrowserState {
    pub fn learned_pick(
        &self,
        profile: &ProfileId,
        typed: &str,
        now: Millis,
    ) -> Option<LearnedPick<'_>> {
        if !self.settings.command_bar_history || profile.is_incognito() {
            return None;
        }
        let engine = self.engine_profile(profile);
        self.typed_redirects.picks.leading(&engine, typed, now)
    }
}
