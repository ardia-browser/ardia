use super::{MockBrowserEngine, MockState};
use crate::error::{EngineError, EngineResult};
use crate::types::{Adoption, EngineProfileId, EngineTabId, EngineWindowId};

impl MockState {
    pub(super) fn admission_busy(
        &mut self,
        window: EngineWindowId,
        profile: Option<EngineProfileId>,
    ) -> EngineResult<bool> {
        let busy = &self.window(window)?.busy_profiles;
        Ok(profile.is_some_and(|id| busy.contains(&id)))
    }

    pub(super) fn admit_tab(
        &mut self,
        window: EngineWindowId,
        profile: EngineProfileId,
    ) -> EngineResult<()> {
        if self.admission_busy(window, Some(profile))? {
            return Err(EngineError::failed(
                "the window is busy closing its tab strip",
            ));
        }
        self.profile(profile)?;
        Ok(())
    }

    pub(super) fn adoption_block(
        &mut self,
        window: EngineWindowId,
        tab: EngineTabId,
    ) -> EngineResult<Option<Adoption>> {
        let entry = self.tab(tab)?;
        let same_window = entry.window == Some(window);
        let profile = entry.info.profile;
        let busy = self.admission_busy(window, profile)? && !same_window;
        Ok(match self.forced_adoptions.get(&tab) {
            Some(Adoption::Refused) => Some(Adoption::Refused),
            Some(Adoption::Busy) => Some(Adoption::Busy),
            _ => busy.then_some(Adoption::Busy),
        })
    }
}

impl MockBrowserEngine {
    pub fn set_tab_admission_busy(
        &self,
        window: EngineWindowId,
        profile: EngineProfileId,
        busy: bool,
    ) {
        let mut state = self.state.lock();
        let profiles = &mut state.window(window).expect("a live window").busy_profiles;
        if busy {
            profiles.insert(profile);
        } else {
            profiles.remove(&profile);
        }
    }
}
