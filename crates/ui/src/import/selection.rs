use super::{ImportBrowser, ImportBrowserProfile, ImportWindowView, Stage};

fn has_profile_row(browser: &ImportBrowser, profile: &ImportBrowserProfile) -> bool {
    !browser.by_spaces() || profile.spaces.is_empty()
}

impl ImportWindowView {
    pub(super) fn selected_profiles<'a>(
        &'a self,
        browser: &'a ImportBrowser,
    ) -> impl Iterator<Item = &'a ImportBrowserProfile> {
        browser.profiles.iter().filter(move |profile| {
            if has_profile_row(browser, profile) {
                self.source_profiles.contains(&profile.id)
            } else {
                profile.spaces.iter().any(|s| self.spaces.contains(&s.id))
            }
        })
    }

    pub fn profiles_ready(&self) -> bool {
        self.chosen()
            .is_some_and(|browser| self.selected_profiles(browser).next().is_some())
    }

    pub(super) fn reconcile_selection(&mut self, fresh: &[ImportBrowser]) {
        let Some(old) = self.chosen().cloned() else {
            return;
        };
        let Some(browser) = fresh.iter().find(|b| b.id == old.id) else {
            if matches!(self.stage, Stage::Profiles | Stage::Unlock { .. }) {
                self.stage = Stage::Choosing;
            }
            return;
        };
        self.source_profiles.retain(|id| {
            [&old, browser].into_iter().all(|b| {
                b.profiles
                    .iter()
                    .any(|p| &p.id == id && has_profile_row(b, p))
            })
        });
        self.spaces.retain(|id| {
            let has_space = |p: &ImportBrowserProfile| p.spaces.iter().any(|s| &s.id == id);
            old.profiles.iter().any(|p| {
                has_space(p)
                    && browser
                        .profiles
                        .iter()
                        .any(|q| q.id == p.id && has_space(q))
            })
        });
        if matches!(self.stage, Stage::Profiles | Stage::Unlock { .. }) {
            if browser.needs_full_disk_access {
                self.stage = Stage::Choosing;
            } else if self.selected_profiles(browser).next().is_none() {
                self.stage = Stage::Profiles;
            }
        }
    }
}
