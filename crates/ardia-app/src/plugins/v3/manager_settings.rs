use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::super::manifest::ManifestV3;
use super::super::{declared, options};
use super::{Manager, WorkGuard};

impl Manager {
    pub fn is_discovering(&self) -> bool {
        self.discovering.load(Ordering::Acquire)
    }

    pub(super) fn settle_declared_at_start(&self) {
        let safe = self.refuses_in_safe_mode();
        {
            let _serial = self.lifecycle.lock();
            if !safe {
                let leftover = self.book.lock().declared_ids();
                for id in leftover {
                    if !self.is_running(&id) && !self.parks(&id) {
                        self.retire_declared(&id);
                    }
                }
            }
        }
        let booted = self.boot.lock().take().is_some();
        self.discovering.store(false, Ordering::Release);
        if booted && !safe {
            self.remember_default();
        }
        self.env.themes_changed();
    }

    pub(super) fn file_keys(&self) -> BTreeSet<String> {
        crate::plugins::defaults::file_keys(&self.config.config_dir)
    }

    pub(super) fn update_settings(&self, patch: declared::Patch) {
        if patch.is_empty() {
            return;
        }
        if let Err(problem) = self.env.dispatch(ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch(patch),
            from_sync: false,
        }) {
            log::warn!(target: "ardia_app::plugins::v3", "a plugin's settings weren't changed: {problem}");
        }
    }

    pub(super) fn apply_declared(&self, id: &str, manifest: &ManifestV3) -> Result<(), String> {
        let claims_default = manifest.default_theme().is_some();
        if !manifest.declares_settings() && !claims_default {
            self.retire_declared(id);
            return Ok(());
        }
        let hash = manifest.capability_hash();
        let browser = self.env.state();
        let file_keys = self.file_keys();
        let patch = {
            let mut book = self.book.lock();
            let on = options::enabled(manifest, book.option_choices(id));
            let wanted = options::wanted_settings(manifest, &on);
            let mut all = book.all_declared().clone();
            let mut record = all.get(id).cloned().unwrap_or_default();
            if claims_default && record.default_claim == 0 {
                record.default_claim = book.next_claim();
            }
            let mut patch = declared::Patch::new();
            if let Some(browser) = browser.as_ref() {
                let keys = if record.applied_for == hash {
                    let before = options::wanted_settings(manifest, &record.options);
                    Some(options::changed_keys(&before, &wanted))
                } else {
                    None
                };
                if keys.as_ref().is_none_or(|keys| !keys.is_empty()) {
                    all.insert(id.to_owned(), record);
                    patch = match keys.as_ref() {
                        None => declared::plan_restore(id, &mut all, &browser.settings, &file_keys),
                        Some(keys) => declared::plan_restore_keys(
                            id,
                            keys,
                            &mut all,
                            &browser.settings,
                            &file_keys,
                        ),
                    };
                    record = all.remove(id).unwrap_or_default();
                    let restored = declared::settled(&browser.settings, &patch);
                    let reapplied: Vec<_> = wanted
                        .iter()
                        .filter(|setting| {
                            keys.as_ref().is_none_or(|keys| keys.contains(&setting.key))
                        })
                        .cloned()
                        .collect();
                    let (applied, steps) = declared::plan_apply(&restored, &reapplied, &file_keys);
                    for (key, value) in applied {
                        patch.retain(|(known, _)| *known != key);
                        patch.push((key, value));
                    }
                    record.settings.extend(steps);
                }
                record.applied_for = hash;
                record.options = on;
            }
            all.insert(id.to_owned(), record);
            book.put_declared(all)?;
            patch
        };
        self.update_settings(patch);
        Ok(())
    }

    pub fn set_option(self: &Arc<Self>, id: &str, option: &str, on: bool) -> bool {
        let Some(manifest) = self.manifest(id) else {
            return false;
        };
        let (saved, landed) = self.write_book_at(|book| book.set_option(&manifest, option, on));
        match saved {
            Ok(true) => {}
            Ok(false) => return false,
            Err(problem) => {
                self.report(id, &problem, landed);
                return false;
            }
        }
        let guard = WorkGuard::enter(self);
        let id = id.to_owned();
        let restyles = manifest
            .option(option)
            .is_some_and(|option| option.theme.is_some());
        let applied =
            crate::counted::thread_under("ardia-plugins-v3", crate::counted::token(), move || {
                let guard = guard;
                guard.0.apply_option_change(&id, restyles);
                guard.0.env.changed();
            });
        if applied.is_err() {
            log::warn!(target: "ardia_app::plugins::v3", "couldn't apply a plugin option change");
        }
        true
    }

    pub(super) fn apply_option_change(&self, id: &str, restyles: bool) {
        let _serial = self.lifecycle.lock();
        let Some((manifest, _)) = self.active(id) else {
            return;
        };
        if let Err(problem) = self.apply_declared(id, &manifest) {
            log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
        }
        if restyles {
            self.env.themes_changed();
        }
    }

    pub(super) fn options_on(&self, manifest: &ManifestV3) -> BTreeSet<String> {
        options::enabled(manifest, self.book.lock().option_choices(&manifest.id))
    }

    pub(in super::super) fn retire_declared(&self, id: &str) {
        let Some(browser) = self.env.state() else {
            return;
        };
        let file_keys = self.file_keys();
        let patch = {
            let mut book = self.book.lock();
            if book
                .declared(id)
                .is_none_or(|record| record.settings.is_empty() && record.applied_for.is_empty())
            {
                return;
            }
            let mut all = book.all_declared().clone();
            let patch = declared::plan_restore(id, &mut all, &browser.settings, &file_keys);
            if let Err(problem) = book.put_declared(all) {
                log::warn!(target: "ardia_app::plugins::v3", "{id}: {problem}");
            }
            patch
        };
        self.update_settings(patch);
    }
}
