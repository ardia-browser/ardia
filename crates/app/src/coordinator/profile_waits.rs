use std::collections::HashMap;
use std::time::{Duration, Instant};

use engine::{EngineBackend, EngineEvent};
use profile::gate::{Gate, Held, hold};
use state::tabs::Tab;
use state::windows::{BrowserWindow, WindowKind};
use state::{BrowserState, ProfileId, TabId, WindowId};
use ui::{DevToolsTool, HostCommand};

use super::{AppCoordinator, Bridge};
use crate::reconcile::PROFILE_ATTEMPTS;
use crate::saved_history::HistoryOrigin;

const PAGE_FOLLOWS: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct ProfileWaits {
    waits: HashMap<ProfileId, (u64, Held)>,
    slides: HashMap<WindowId, ProfileSlide>,
}

impl ProfileWaits {
    pub(super) fn navigation_origin(&self, tab: &Tab) -> Option<Box<HistoryOrigin>> {
        let slide = self.slides.get(&tab.window_id)?;
        if slide.profile != tab.profile_id || tab.url.is_empty() {
            return None;
        }
        Some(Box::new(HistoryOrigin::of(tab)))
    }

    pub(super) fn shortcuts_for(&mut self, tab: &TabId) -> Option<&mut Vec<HostCommand>> {
        self.slides
            .values_mut()
            .find(|slide| slide.tab.as_ref() == Some(tab))
            .map(|slide| &mut slide.shortcuts)
    }

    #[cfg(test)]
    pub(crate) fn slides_left(&self) -> usize {
        self.slides.len()
    }

    pub(crate) fn has_shortcuts(&self, tab: &TabId) -> bool {
        self.slides
            .values()
            .any(|slide| slide.tab.as_ref() == Some(tab) && !slide.shortcuts.is_empty())
    }

    pub(crate) fn clear_shortcuts(&mut self, tab: &TabId) {
        if let Some(shortcuts) = self.shortcuts_for(tab) {
            shortcuts.clear();
        }
    }

    pub(crate) fn stop_once_bound(&mut self, tab: &TabId) {
        if let Some(shortcuts) = self.shortcuts_for(tab) {
            *shortcuts = vec![HostCommand::StopLoading(tab.clone())];
        }
    }

    pub(super) fn covers_page(&self, tab: &Tab, now: Instant) -> bool {
        self.slides.get(&tab.window_id).is_some_and(|slide| {
            slide.profile == tab.profile_id
                && slide
                    .deadline
                    .is_some_and(|deadline| now < deadline + PAGE_FOLLOWS)
        })
    }

    pub(super) fn end_slide(&mut self, tab: &TabId) {
        self.slides
            .retain(|_, slide| slide.tab.as_ref() != Some(tab));
    }

    pub(super) fn cancel_stop(&mut self, tab: &TabId) {
        if let Some(shortcuts) = self.shortcuts_for(tab) {
            shortcuts.retain(|command| !matches!(command, HostCommand::StopLoading(_)));
        }
    }

    pub fn insert(&mut self, profile: ProfileId, wait: u64) -> Option<u64> {
        self.waits
            .insert(profile, (wait, hold(Gate::ProfileWaits)))
            .map(|(was, _)| was)
    }

    pub fn remove(&mut self, profile: &ProfileId) -> Option<u64> {
        self.waits.remove(profile).map(|(wait, _)| wait)
    }

    pub fn get(&self, profile: &ProfileId) -> Option<&u64> {
        self.waits.get(profile).map(|(wait, _)| wait)
    }

    pub fn contains_key(&self, profile: &ProfileId) -> bool {
        self.waits.contains_key(profile)
    }

    pub fn keys(&self) -> impl Iterator<Item = &ProfileId> {
        self.waits.keys()
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&ProfileId, &mut u64) -> bool) {
        self.waits.retain(|profile, (wait, _)| keep(profile, wait));
    }
}

struct ProfileSlide {
    profile: ProfileId,
    tab: Option<TabId>,
    deadline: Option<Instant>,
    shortcuts: Vec<HostCommand>,
}

fn runs_once_bound(command: &HostCommand) -> bool {
    matches!(
        command,
        HostCommand::GoBack(_)
            | HostCommand::BackToOpener(_)
            | HostCommand::GoForward(_)
            | HostCommand::GoToOffset(..)
            | HostCommand::StopLoading(_)
    )
}

fn devtools_command(command: &HostCommand) -> bool {
    matches!(
        command,
        HostCommand::ToggleDevTools(_)
            | HostCommand::DevToolsTool(..)
            | HostCommand::ShowDevToolsPanel(..)
    )
}

fn cancels_tool_request(pending: &mut Vec<HostCommand>, next: &HostCommand) -> bool {
    if devtools_command(next)
        && let Some(index) = pending
            .iter()
            .rposition(|command| !matches!(command, HostCommand::ZoomStep(..)))
        && devtools_command(&pending[index])
    {
        match (pending.remove(index), next) {
            (_, HostCommand::ToggleDevTools(_)) => return true,
            (HostCommand::DevToolsTool(_, shown), HostCommand::DevToolsTool(_, requested))
                if shown == *requested && shown != DevToolsTool::Inspect =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

impl Bridge {
    pub(crate) fn profile_gave_up(&self, profile: &ProfileId) -> bool {
        let exhausted = |id: &ProfileId| {
            self.profile_failures.get(id).copied().unwrap_or(0) >= PROFILE_ATTEMPTS
        };
        exhausted(profile) || profile.is_incognito() && exhausted(&profile.incognito_original())
    }

    pub(crate) fn forget_given_up_slides(&mut self) {
        let mut slides = std::mem::take(&mut self.profile_waits.slides);
        slides.retain(|_, slide| !self.profile_gave_up(&slide.profile));
        self.profile_waits.slides = slides;
    }
}

impl AppCoordinator {
    pub(super) fn note_navigation_origin(&self, from: &Tab) {
        let mut bridge = self.bridge.lock();
        if bridge.tabs.by_left(&from.id).is_none() && from.live.navigation.is_none() {
            let origin = bridge.profile_waits.navigation_origin(from);
            bridge.runtime_mut(&from.id).engine.slide_origin = origin;
        }
        let runtime = bridge.runtime_mut(&from.id);
        let shown = runtime.new_tab_shown.take().is_some();
        runtime.back_to_new_tab |= from.url.is_empty() || shown;
    }

    pub(super) fn route_slide_shortcut(&self, command: HostCommand) -> Option<HostCommand> {
        let tab = match &command {
            HostCommand::ZoomStep(tab, _)
            | HostCommand::ToggleDevTools(tab)
            | HostCommand::DevToolsTool(tab, _)
            | HostCommand::ShowDevToolsPanel(tab, _)
            | HostCommand::GoBack(tab)
            | HostCommand::BackToOpener(tab)
            | HostCommand::GoForward(tab)
            | HostCommand::GoToOffset(tab, _) => tab,
            _ => return Some(command),
        };
        let page = {
            let mut bridge = self.bridge.lock();
            if bridge.profile_waits.shortcuts_for(tab).is_none() {
                return Some(command);
            }
            bridge.tabs.by_left(tab).copied()
        };
        if self.runs_in_webkit(tab) {
            return Some(command);
        }
        let ready = page.is_some_and(|page| {
            runs_once_bound(&command)
                || devtools_command(&command)
                    && self.engine().is_some_and(|engine| {
                        engine
                            .tab_info(page)
                            .is_ok_and(|info| info.tab_id > 0 && !info.closed)
                    })
        });
        let mut bridge = self.bridge.lock();
        let Some(pending) = bridge.profile_waits.shortcuts_for(tab) else {
            return Some(command);
        };
        if cancels_tool_request(pending, &command) {
            return None;
        }
        if ready && !pending.iter().any(runs_once_bound) {
            return Some(command);
        }
        pending.push(command);
        None
    }

    pub(crate) fn page_has_history(&self, tab: &TabId) -> bool {
        let (Some(page), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            return false;
        };
        let Ok(info) = engine.tab_info(page) else {
            return true;
        };
        let not_reported_yet = info.url.is_empty() && info.tab_id > 0;
        info.can_go_back
            || not_reported_yet
                && !engine.navigation_entries(page).is_ok_and(|entries| {
                    entries.iter().position(|entry| entry.current).unwrap_or(0) == 0
                })
    }

    pub(super) fn back_waits_for_history(&self, tab: &TabId) -> bool {
        let state = self.store().snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return false;
        };
        if self.runs_in_webkit(tab) {
            return false;
        }
        let mut bridge = self.bridge.lock();
        if bridge.tabs.by_left(tab).is_some() {
            return false;
        }
        if state
            .active_tab(listed.window_id.as_str())
            .is_some_and(|active| active.id == *tab)
        {
            let slides = &mut bridge.profile_waits.slides;
            let deadline = slides
                .get(&listed.window_id)
                .filter(|slide| slide.profile == listed.profile_id)
                .and_then(|slide| slide.deadline);
            slides.insert(
                listed.window_id.clone(),
                ProfileSlide {
                    profile: listed.profile_id.clone(),
                    tab: Some(tab.clone()),
                    deadline,
                    shortcuts: vec![HostCommand::BackToOpener(tab.clone())],
                },
            );
            drop(bridge);
            self.mark_dirty();
        }
        true
    }

    pub(crate) fn waits_for_profile_slide(&self, window: &BrowserWindow) -> bool {
        if self.backend != EngineBackend::Mac
            || window.kind != WindowKind::Main
            || window
                .active_tab()
                .is_some_and(|tab| self.runs_in_webkit(tab))
        {
            return false;
        }
        let now = self.clock_now();
        {
            let bridge = self.bridge.lock();
            if bridge
                .window_profiles
                .get(&window.id)
                .is_none_or(|old| old == &window.profile_id)
                || bridge.profile_failures.contains_key(&window.profile_id)
            {
                return false;
            }
            if let Some(slide) = bridge.profile_waits.slides.get(&window.id)
                && slide.profile == window.profile_id
            {
                return slide.deadline.is_some_and(|deadline| now < deadline);
            }
        }
        let Some(deadline) =
            ui::sidebar::pager::profile_load_at(window.id.as_str(), &window.profile_id)
                .filter(|at| *at > now)
        else {
            return false;
        };
        let id = window.id.clone();
        self.bridge.lock().profile_waits.slides.insert(
            id.clone(),
            ProfileSlide {
                profile: window.profile_id.clone(),
                tab: window.active_tab().cloned(),
                deadline: Some(deadline),
                shortcuts: Vec::new(),
            },
        );
        let wake = self.clock().sleep_until("ardia-profile-slide", deadline);
        let me = self.weak();
        self.spawn(async move {
            let expired = wake.await;
            let Some(app) = me.upgrade() else { return };
            if let Some(slide) = app.bridge.lock().profile_waits.slides.get_mut(&id)
                && slide.deadline == Some(deadline)
                && expired.is_err()
            {
                slide.deadline = None;
            }
            app.mark_dirty();
            let late = app
                .clock()
                .sleep_until("ardia-late-page", deadline + PAGE_FOLLOWS);
            drop(app);
            let _ = late.await;
            if let Some(app) = me.upgrade() {
                app.touch(id);
                app.wake();
            }
        });
        true
    }

    pub(crate) fn cancel_interrupted_slide_shortcuts(&self, event: &EngineEvent) {
        if let EngineEvent::LoadFailed { tab, .. }
        | EngineEvent::NavigationBecameDownload { tab, .. }
        | EngineEvent::RendererGone { tab, .. }
        | EngineEvent::TabWillClose { tab }
        | EngineEvent::TabRemoved { tab, .. } = event
            && let Some(id) = self.state_tab(*tab)
        {
            self.bridge.lock().profile_waits.clear_shortcuts(&id);
        }
    }

    pub(crate) fn finish_profile_slides(&self, state: &BrowserState) {
        let mut ready = Vec::new();
        let mut traversals = Vec::new();
        {
            let mut bridge = self.bridge.lock();
            if bridge.profile_waits.slides.is_empty() {
                return;
            }
            let mut slides = std::mem::take(&mut bridge.profile_waits.slides);
            slides.retain(|id, slide| {
                let Some(window) = state.windows.get(id) else {
                    return false;
                };
                if window.profile_id != slide.profile
                    || bridge.profile_gave_up(&slide.profile)
                    || bridge
                        .windows
                        .by_left(id)
                        .is_none_or(|w| bridge.closing_windows.contains_key(w))
                {
                    return false;
                }
                if window.active_tab() != slide.tab.as_ref() {
                    slide.shortcuts.clear();
                    slide.tab = window.active_tab().cloned();
                }
                if bridge.profiles.engine_of(&slide.profile).is_none() {
                    return true;
                }
                if let Some(tab) = &slide.tab
                    && !bridge.runtime(tab).closing
                    && bridge.window_profiles.get(id) == Some(&slide.profile)
                {
                    if bridge.tabs.by_left(tab).is_none() {
                        return bridge.runtime(tab).engine.pending_restore.is_some();
                    }
                    if let Some(index) = slide.shortcuts.iter().position(runs_once_bound) {
                        traversals.push((tab.clone(), slide.shortcuts.split_off(index)));
                        return true;
                    }
                    if !slide.shortcuts.is_empty()
                        && bridge.runtime(tab).engine.first_page == super::FirstPage::Pending
                        && state.tab(tab.as_str()).is_some_and(|listed| {
                            !state::tabs::is_blank_address(&listed.url)
                                && ui::InternalPage::of(&listed.url).is_none()
                        })
                    {
                        if let Some(index) = slide.shortcuts.iter().position(devtools_command) {
                            ready.push(slide.shortcuts.remove(index));
                        }
                        return true;
                    }
                    ready.append(&mut slide.shortcuts);
                }
                false
            });
            bridge.profile_waits.slides = slides;
        }
        for (tab, commands) in traversals {
            for command in commands {
                if !runs_once_bound(&command)
                    && let Some(pending) = self.bridge.lock().profile_waits.shortcuts_for(&tab)
                {
                    if !cancels_tool_request(pending, &command) {
                        pending.push(command);
                    }
                    continue;
                }
                self.send_host_command(command);
            }
            self.mark_dirty();
        }
        for command in ready {
            self.send_host_command(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_up_profile_takes_what_waited_in_its_private_window_with_it() {
        let (window, private_window) = (WindowId::new("w"), WindowId::new("p"));
        let work = ProfileId::new("work");
        let private = ProfileId::incognito(&private_window, &work);
        for (failed, left) in [
            (&work, vec![]),
            (&private, vec![&window]),
            (&ProfileId::new("other"), vec![&private_window, &window]),
        ] {
            let mut bridge = Bridge::default();
            for (window, profile) in [(&window, &work), (&private_window, &private)] {
                bridge.profile_waits.slides.insert(
                    window.clone(),
                    ProfileSlide {
                        profile: profile.clone(),
                        tab: None,
                        deadline: None,
                        shortcuts: Vec::new(),
                    },
                );
            }
            bridge
                .profile_failures
                .insert(failed.clone(), PROFILE_ATTEMPTS);
            bridge.forget_given_up_slides();
            let mut waiting: Vec<_> = bridge.profile_waits.slides.keys().collect();
            waiting.sort();
            assert_eq!(waiting, left, "{failed}");
        }
    }

    #[test]
    fn profile_waits_keep_the_map_contract_while_holding_the_gate() {
        let mut waits = ProfileWaits::default();
        waits.insert(ProfileId::new("a"), 1);
        waits.insert(ProfileId::new("b"), 2);
        assert_eq!(waits.insert(ProfileId::new("a"), 3), Some(1));
        assert_eq!(waits.get(&ProfileId::new("a")), Some(&3));
        waits.retain(|profile, _| profile.as_str() != "b");
        assert_eq!(waits.remove(&ProfileId::new("a")), Some(3));
        assert!(!waits.contains_key(&ProfileId::new("a")));
        assert_eq!(waits.keys().count(), 0);
    }
}
