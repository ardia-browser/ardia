use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use ardia_state::{BrowserState, ProfileId, WindowId};

use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;

pub const TOKEN_PROFILES_CALL: &str = "ac_cli_token_profiles";

pub const SETTING: &str = "Settings › Advanced › Profiles the ardia command can use";

const SERVED_WHILE_LIMITED: &[&str] = &[
    "hello",
    "caller",
    "methods",
    "commands",
    "subscribe",
    "answer",
    "profile",
    "quit",
    "run",
    "windows",
    "workspace",
    "apply",
    "tabs.list",
    "tabs.hold",
    "tabs.consoleDelta",
    "tabs.release",
    "tabs.get",
    "tabs.navigate",
    "tabs.reload",
    "tabs.back",
    "tabs.forward",
    "tabs.duplicate",
    "tabs.setPinnedUrl",
    "tabs.returnToPinnedUrl",
    "tabs.snapshot",
    "tabs.pageDelta",
    "tabs.networkDelta",
    "tabs.act",
    "tabs.waitSettled",
    "tabs.hitTest",
    "tabs.click",
    "tabs.screenshot",
    "tabs.diagnostics",
    "tabs.input",
    "tabs.setInterceptors",
    "tabs.getInterceptors",
    "tabs.answerDialog",
    "control.devtoolsEndpoint",
    "windows.get",
    "windows.create",
    "windows.close",
    "windows.focus",
    "windows.setLayout",
    "windows.switchProfile",
    "windows.geometry",
    "windows.setFrame",
    "windows.setMaximized",
    "windows.setFullScreen",
    "littleArdia.open",
    "littleArdia.close",
    "littleArdia.toMain",
    "history.search",
    "history.remove",
    "history.clear",
    "pins.folders",
    "pins.createFolder",
    "pins.renameFolder",
    "pins.removeFolder",
    "pins.addToFolder",
    "pins.removeFromFolder",
    "profiles.list",
    "profiles.update",
    "profiles.setLook",
    "profiles.setDefault",
    "profiles.delete",
    "splits.list",
    "splits.create",
    "splits.separate",
    "splits.removeTab",
    "splits.resize",
    "splits.flip",
    "splits.setOrientation",
    "peek.list",
    "peek.open",
    "peek.close",
    "peek.toTab",
    "offscreen",
    "media.list",
    "media.control",
    "devtools.attach",
    "devtools.send",
    "devtools.batch",
    "devtools.detach",
    "devtools.sessions",
    "devtools.issues",
    "devtools.styles",
    "devtools.stackTrace",
    "devtools.causeChainFunction",
    "devtools.logpoint",
    "devtools.logpoints",
    "devtools.clearLogpoint",
    "devtools.perfTrace",
    "devtools.perfInsight",
    "permissions.prompts",
    "permissions.respond",
    "passwords.prompts",
    "passwords.respond",
    "autofill.prompts",
    "autofill.respond",
    "menus.open",
    "menus.choose",
    "menus.dismiss",
    "menus.bar",
    "menus.runBar",
    "presets.describe",
    "presets.apply",
    "settings.get",
    "settings.schema",
    "settings.set",
    "settings.reset",
    "search.engines",
    "search.setDefault",
    "search.add",
    "search.update",
    "search.remove",
    "search.sites",
    "search.addSite",
    "search.updateSite",
    "search.removeSite",
    "features.status",
];

const COMMANDS_THAT_REACH_OTHER_PROFILES: &[&str] = &[
    "newWindow",
    "newLittleArdia",
    "reopenClosedWindow",
    "clearRecentlyClosed",
    "mergeAllWindows",
    "nextProfile",
    "previousProfile",
];

pub fn limited(state: &BrowserState) -> bool {
    state.settings.cli_profiles.is_some()
}

pub fn reaches(state: &BrowserState, profile: &ProfileId) -> bool {
    state.settings.cli_may_use_profile(profile.as_str())
}

pub fn refusal(what: impl std::fmt::Display) -> ControlError {
    ControlError::new(
        "refused",
        format!("{what} is outside the profiles the ardia command can use ({SETTING})."),
    )
}

pub fn method_refusal(state: &BrowserState, method: &str) -> Option<ControlError> {
    (limited(state) && !SERVED_WHILE_LIMITED.contains(&method)).then(|| {
        ControlError::new(
            "refused",
            format!(
                "{method} can reach profiles the ardia command can't use, so it's off while the command is limited to some profiles ({SETTING})."
            ),
        )
    })
}

pub fn command_refusal(state: &BrowserState, command: &str) -> Option<ControlError> {
    (limited(state) && COMMANDS_THAT_REACH_OTHER_PROFILES.contains(&command)).then(|| {
        ControlError::new(
            "refused",
            format!(
                "{command} can reach profiles the ardia command can't use, so it's off while the command is limited to some profiles ({SETTING})."
            ),
        )
    })
}

pub fn holds_other_profiles(state: &BrowserState, window: &WindowId) -> Option<ControlError> {
    let held = state.window(window.as_str())?.tab_ids.iter().any(|tab| {
        state
            .tab(tab.as_str())
            .is_some_and(|t| !t.profile_id.is_incognito() && !reaches(state, &t.profile_id))
    });
    held.then(|| {
        ControlError::new(
            "refused",
            format!(
                "Window {window} also holds tabs of profiles the ardia command can't use ({SETTING})."
            ),
        )
    })
}

pub fn default_profile(state: &BrowserState) -> Result<ProfileId, ControlError> {
    let chosen = ProfileId::new(&state.settings.default_profile_id);
    if !limited(state) || reaches(state, &chosen) {
        return Ok(chosen);
    }
    state
        .profile_order
        .iter()
        .find(|p| !p.is_incognito() && state.profile(p.as_str()).is_some() && reaches(state, p))
        .cloned()
        .ok_or_else(|| {
            ControlError::new(
                "refused",
                format!("The ardia command can't use any profile ({SETTING})."),
            )
        })
}

pub fn engine_folders(state: &BrowserState) -> Option<Vec<String>> {
    if !limited(state) {
        return None;
    }
    let mut folders: BTreeMap<String, bool> = BTreeMap::new();
    for profile in state.profiles.keys().filter(|p| !p.is_incognito()) {
        let folder = crate::reconcile::canonical_profile_folder(state, profile);
        let allowed = reaches(state, profile);
        folders
            .entry(folder)
            .and_modify(|all| *all &= allowed)
            .or_insert(allowed);
    }
    Some(
        folders
            .into_iter()
            .filter_map(|(folder, allowed)| allowed.then_some(folder))
            .collect(),
    )
}

#[derive(Default)]
pub struct ScopeChanges {
    changes: AtomicU64,
    seen: parking_lot::Mutex<Option<Vec<String>>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TokenProfiles {
    asked: Option<Option<Vec<String>>>,
    applied: Option<Option<Vec<String>>>,
    issued: u64,
    cut_at: Option<u64>,
}

impl AppCoordinator {
    pub(crate) fn note_profile_scope(&self, update: &ardia_state::Update) {
        use ardia_state::Topics;
        let topics = update.changes.topics;
        if topics.intersects(Topics::SETTINGS) {
            let now = update.state.settings.cli_profiles.clone();
            let changed = {
                let mut seen = self.profile_scope.seen.lock();
                let changed = *seen != now;
                *seen = now;
                changed
            };
            if changed {
                self.profile_scope.changes.fetch_add(1, Ordering::AcqRel);
                self.post(|coordinator| coordinator.end_work_outside_profile_scope());
                return;
            }
        }
        if limited(&update.state) && topics.intersects(Topics::TABS | Topics::PROFILES) {
            self.post(|coordinator| coordinator.end_work_outside_profile_scope());
        }
    }

    pub(crate) fn profile_scope_mark(&self) -> u64 {
        self.profile_scope.changes.load(Ordering::Acquire)
    }

    pub(crate) fn note_token_issued(&self) {
        self.bridge.lock().token_profiles.issued += 1;
    }

    pub(crate) fn tab_scope_refusal(&self, mark: u64, tab: &str) -> Option<ControlError> {
        if let Some(changed) = self.changed_scope_refusal(mark) {
            return Some(changed);
        }
        let state = self.store().snapshot();
        let outside = state
            .tab(tab)
            .is_some_and(|t| !t.profile_id.is_incognito() && !reaches(&state, &t.profile_id));
        outside.then(|| refusal(format_args!("Tab {tab}")))
    }

    pub(crate) fn changed_scope_refusal(&self, mark: u64) -> Option<ControlError> {
        (self.profile_scope_mark() != mark && limited(&self.store().snapshot())).then(|| {
            ControlError::new(
                "refused",
                format!(
                    "The profiles the ardia command can use changed while this request ran, so its answer was dropped; ask again ({SETTING})."
                ),
            )
        })
    }

    pub(crate) fn end_work_outside_profile_scope(&self) {
        crate::control_ops::devtools::end_outside_profile_scope(self);
    }

    pub(crate) fn sync_token_profiles(&self) {
        if !self.on_main_thread() {
            self.post(|coordinator| coordinator.sync_token_profiles());
            return;
        }
        let Some(engine) = self.engine().filter(|engine| engine.is_started()) else {
            return;
        };
        let wanted = engine_folders(&self.store().snapshot());
        {
            let mut bridge = self.bridge.lock();
            let book = &mut bridge.token_profiles;
            let unchanged = match &book.asked {
                Some(asked) => *asked == wanted,
                None => wanted.is_none(),
            };
            if unchanged {
                return;
            }
            book.asked = Some(wanted.clone());
        }
        let args = serde_json::json!({ "profiles": wanted }).to_string();
        let call = engine.call_service(TOKEN_PROFILES_CALL, "", &args);
        let weak = self.weak();
        self.spawn(async move {
            let applied = call.await.is_ok();
            let Some(coordinator) = weak.upgrade() else {
                return;
            };
            let cut = {
                let mut bridge = coordinator.bridge.lock();
                let book = &mut bridge.token_profiles;
                if book.asked.as_ref() != Some(&wanted) {
                    return;
                }
                if applied {
                    book.applied = Some(wanted);
                    return;
                }
                book.asked = None;
                book.applied = None;
                let uncut = wanted.is_some() && book.cut_at != Some(book.issued);
                if uncut {
                    book.cut_at = Some(book.issued);
                }
                uncut
            };
            if cut {
                coordinator.cut_tokens_the_engine_cannot_limit();
            }
        });
    }

    fn cut_tokens_the_engine_cannot_limit(&self) {
        if !self.program_control_on() {
            return;
        }
        ardia_telemetry::counts::count("cli_token_profiles_unconfirmed_restarts");
        self.with_program_control(|book| {
            book.want(false, None);
            book.want(true, None);
        });
        self.sync_control_server();
    }

    pub(crate) fn token_profiles_refusal(&self) -> Option<ControlError> {
        let wanted = engine_folders(&self.store().snapshot())?;
        let applied = self.bridge.lock().token_profiles.applied.clone();
        if applied == Some(Some(wanted)) {
            return None;
        }
        self.sync_token_profiles();
        Some(ControlError::new(
            "failed",
            format!(
                "Ardia's engine hasn't limited the DevTools token to the profiles the ardia command can use yet, so it isn't handed out; ask again ({SETTING})."
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_folder_reaches_the_engine_only_while_every_profile_on_it_is_allowed() {
        use ardia_state::actions::Action;
        use ardia_state::settings::SettingsPatch;
        let store = ardia_state::BrowserStore::in_memory(
            BrowserState::from_session(
                ardia_state::persistence::session::SessionData::fresh(
                    ardia_state::persistence::session::LoadOptions::default(),
                ),
                1_795_000_000_000,
            ),
            ardia_state::ids::IdGen::with_launch("folders"),
        );
        let made = |name: &str| {
            store
                .dispatch(Action::CreateProfile {
                    name: name.into(),
                    color: None,
                    icon: None,
                })
                .expect("profile")
                .profile
                .expect("profile id")
        };
        let home = ProfileId::new(&store.snapshot().settings.default_profile_id);
        let work = made("Work");
        let side = made("Side");
        store
            .dispatch(Action::ShareProfileData {
                profile: side.clone(),
                with: work.clone(),
            })
            .expect("shared");
        let limit = |allowed: Option<Vec<&str>>| {
            store
                .dispatch(Action::UpdateSettings {
                    patch: SettingsPatch::new().set("cliProfiles", allowed),
                    from_sync: false,
                })
                .expect("limited");
            engine_folders(&store.snapshot())
        };
        let state = store.snapshot();
        let folder = |p: &ProfileId| crate::reconcile::canonical_profile_folder(&state, p);
        assert_eq!(folder(&work), folder(&side));
        assert_ne!(folder(&home), folder(&work));
        assert_eq!(limit(None), None);
        assert_eq!(
            limit(Some(vec![home.as_str(), work.as_str()])),
            Some(vec![folder(&home)])
        );
        let mut both = vec![folder(&home), folder(&work)];
        both.sort();
        assert_eq!(
            limit(Some(vec![home.as_str(), work.as_str(), side.as_str()])),
            Some(both)
        );
        assert_eq!(limit(Some(vec!["deleted-profile"])), Some(Vec::new()));
    }

    #[test]
    fn every_method_served_while_limited_is_a_real_method() {
        for method in SERVED_WHILE_LIMITED {
            assert!(
                crate::control_protocol::is_method(method),
                "{method} isn't a control method"
            );
        }
    }

    #[test]
    fn every_command_kept_from_a_limited_ardia_command_is_a_real_command() {
        for command in COMMANDS_THAT_REACH_OTHER_PROFILES {
            assert!(
                crate::control_methods::catalog_command(command).is_some(),
                "{command} isn't a command"
            );
        }
    }
}
