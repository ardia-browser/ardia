use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_engine::{Adoption, BrowserEngine, EngineError, EngineTabId, EngineWindowId};
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, WindowId};

use super::WINDOW_ATTEMPTS;
use crate::coordinator::{AppCoordinator, Bridge, StrayTab};

pub(super) const ADOPTION_RETRIES: u32 = 10;
pub(super) const ADOPTION_DELAY: Duration = Duration::from_millis(16);
pub(super) const ADOPTION_PARK_POLL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AdoptionRetry {
    target: EngineWindowId,
    source: Option<EngineWindowId>,
    busy: u32,
    failures: u32,
    pub(super) wait: AdoptionWait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AdoptionWait {
    Timer(Instant),
    Window(Instant),
    Ready,
}

impl AppCoordinator {
    pub(crate) fn wake_adoptions(&self, window: EngineWindowId, can_take_tabs: bool) {
        for retry in self.bridge.lock().adoption_retries.values_mut() {
            if retry.source == Some(window)
                || (can_take_tabs && retry.source.is_none() && retry.target == window)
            {
                retry.wait = AdoptionWait::Ready;
            }
        }
        self.mark_dirty();
    }

    fn try_adoption(
        &self,
        engine: &dyn BrowserEngine,
        target: EngineWindowId,
        tab: EngineTabId,
        stray_source: Option<EngineWindowId>,
    ) -> Adoption {
        let now = self.clock_now();
        let mut pending = {
            let mut bridge = self.bridge.lock();
            if let Some(retry) = bridge.adoption_retries.get(&tab)
                && retry.target == target
                && match retry.wait {
                    AdoptionWait::Ready => false,
                    AdoptionWait::Timer(due) | AdoptionWait::Window(due) => now < due,
                }
            {
                return Adoption::Busy;
            }
            bridge.adoption_retries.remove(&tab)
        }
        .filter(|retry| retry.target == target)
        .unwrap_or(AdoptionRetry {
            target,
            source: None,
            busy: 0,
            failures: 0,
            wait: AdoptionWait::Ready,
        });
        let backoff = |attempt: u32| ADOPTION_DELAY * (1 << attempt.min(4));
        let result = engine.adopt_tab(target, tab);
        let busy = matches!(result, Ok(Adoption::Busy));
        let parked = busy && pending.busy >= ADOPTION_RETRIES;
        let delay = match result {
            Ok(Adoption::Adopted) => return Adoption::Adopted,
            Ok(Adoption::Refused) if stray_source.is_none() => return Adoption::Refused,
            Ok(Adoption::Refused) | Err(_) => {
                if pending.failures >= ADOPTION_RETRIES {
                    return Adoption::Refused;
                }
                pending.source = stray_source;
                let delay = backoff(pending.failures);
                pending.failures += 1;
                delay
            }
            Ok(Adoption::Busy) => {
                pending.source = None;
                if parked {
                    ADOPTION_PARK_POLL
                } else {
                    let delay = backoff(pending.busy);
                    pending.busy += 1;
                    delay
                }
            }
        };
        let due = self.clock_now() + delay;
        pending.wait = if parked {
            AdoptionWait::Window(due)
        } else {
            AdoptionWait::Timer(due)
        };
        self.bridge.lock().adoption_retries.insert(tab, pending);
        let ready = move |app: &AppCoordinator, elapsed: bool| {
            if let Some(retry) = app.bridge.lock().adoption_retries.get_mut(&tab)
                && *retry == pending
            {
                retry.wait = if elapsed {
                    AdoptionWait::Ready
                } else if !busy {
                    retry.failures = ADOPTION_RETRIES;
                    AdoptionWait::Ready
                } else {
                    AdoptionWait::Window(due)
                };
            }
        };
        let clock = self.clock();
        if clock.injected() {
            let me = self.weak();
            let timer = clock.sleep_until("ardia-tab-adoption", due);
            self.spawn(async move {
                let elapsed = timer.await.is_ok();
                if let Some(app) = me.upgrade() {
                    app.post(move |app| ready(app, elapsed));
                }
            });
        } else if !self.later_under(
            "ardia-tab-adoption",
            crate::counted::token(),
            delay,
            move |app| ready(app, true),
        ) {
            ready(self, false);
            if !busy {
                self.mark_dirty();
            }
            log::warn!("{tab} couldn't schedule its move to {target}");
        }
        Adoption::Busy
    }

    pub(crate) fn capture_private_stray_url(
        &self,
        state: &BrowserState,
        window: &WindowId,
        stray: &StrayTab,
        url: &str,
        title: Option<&str>,
    ) {
        if stray.rewrite.is_some() || ardia_state::tabs::is_blank_address(url) {
            return;
        }
        let Some(listed) = state.tabs.get(&stray.placeholder) else {
            return;
        };
        let unedited = ardia_state::tabs::is_blank_address(&listed.url)
            || stray.captured_url.as_deref() == Some(listed.url.as_str());
        if listed.window_id != *window
            || !listed.is_incognito()
            || state
                .windows
                .get(window)
                .is_none_or(|w| w.kind != WindowKind::Incognito)
            || !unedited
            || listed.url == url
            || listed.live.navigation.is_some()
        {
            return;
        }
        if let Some(current) = self.bridge.lock().strays.get_mut(window)
            && current.page == stray.page
        {
            current.captured_url = Some(url.to_owned());
        }
        self.dispatch_quietly(Action::UpdatePage {
            tab: stray.placeholder.clone(),
            update: PageUpdate {
                url: Some(url.to_owned()),
                title: title.filter(|t| !t.is_empty()).map(str::to_owned),
                ..PageUpdate::default()
            },
        });
    }

    pub(super) fn take_in_strays(&self, state: &BrowserState, engine: &Arc<dyn BrowserEngine>) {
        let strays = self.bridge.lock().strays.clone();
        for (window, stray) in strays {
            let page = stray.page;
            let info = match engine.tab_info(page) {
                Err(EngineError::UnknownTab(_))
                | Ok(ardia_engine::TabInfo { closed: true, .. }) => {
                    self.forget_unbound_commits(page);
                    self.on_tab_will_close(page);
                    continue;
                }
                Ok(info) => Some(info),
                Err(_) => None,
            };
            if let Some(info) = info.as_ref() {
                self.capture_private_stray_url(
                    state,
                    &window,
                    &stray,
                    &info.url,
                    Some(&info.title),
                );
            }
            if state.windows.contains_key(&window)
                && state
                    .tabs
                    .get(&stray.placeholder)
                    .is_some_and(|tab| tab.window_id == window)
                && let Some(source) = self.engine_window(&stray.source)
            {
                if let Some(target) = self.engine_window(&window) {
                    match self.try_adoption(engine.as_ref(), target, page, Some(source)) {
                        Adoption::Busy => continue,
                        Adoption::Adopted => {
                            self.bridge.lock().strays.remove(&window);
                            self.bind_tab(&stray.placeholder, page, &window);
                            let pending_nav = self
                                .store()
                                .snapshot()
                                .tabs
                                .get(&stray.placeholder)
                                .and_then(|tab| tab.live.navigation.clone())
                                .filter(|url| !url.is_empty());
                            if let Some(url) = pending_nav {
                                self.load_into_tab(&stray.placeholder, &url);
                            } else {
                                stray.apply_rewrite(engine.as_ref());
                            }
                            continue;
                        }
                        Adoption::Refused => {
                            log::warn!("{page} couldn't move to {target}, reopening in {window}");
                        }
                    }
                } else if self
                    .bridge
                    .lock()
                    .window_failures
                    .get(&window)
                    .is_none_or(|n| *n < WINDOW_ATTEMPTS)
                {
                    continue;
                }
            }
            self.forget_unbound_commits(page);
            let mut bridge = self.bridge.lock();
            bridge.strays.remove(&window);
            bridge.adoption_retries.remove(&page);
            bridge.closing_tabs.insert(page);
            drop(bridge);
            if let Err(problem) = engine.close_now(page) {
                if problem.is_gone() {
                    self.bridge.lock().closing_tabs.remove(&page);
                } else {
                    log::warn!("{page} couldn't close after its move failed: {problem}");
                }
            }
        }
    }

    pub(super) fn adopt_moved_tabs(&self, state: &BrowserState, engine: &Arc<dyn BrowserEngine>) {
        let moved: Vec<_> = {
            let bridge = self.bridge.lock();
            bridge
                .tabs
                .iter()
                .filter_map(|(tab, engine_tab)| {
                    let listed = state.tab(tab.as_str())?;
                    let home = bridge.tab_home(tab)?;
                    (*home != listed.window_id).then(|| {
                        (
                            tab.clone(),
                            *engine_tab,
                            home.clone(),
                            listed.window_id.clone(),
                        )
                    })
                })
                .collect()
        };
        for (tab, engine_tab, home, target) in moved {
            let Some(engine_window) = self.engine_window(&target) else {
                continue;
            };
            match self.try_adoption(engine.as_ref(), engine_window, engine_tab, None) {
                Adoption::Adopted => {
                    self.bridge.lock().set_tab_home(tab, target);
                    self.forget_page_views(engine_tab);
                }
                Adoption::Busy => {}
                Adoption::Refused => {
                    let previous = self.bridge.lock().tab_windows.get(&home).cloned();
                    match self
                        .store()
                        .return_moved_tab(&tab, &target, &home, previous.as_deref())
                    {
                        Ok(()) => {
                            if !engine.app_owns_windows()
                                && let Some(source_engine) = self.engine_window(&home)
                                && let Some(restored) = self
                                    .store()
                                    .snapshot()
                                    .window(home.as_str())
                                    .map(|w| w.kind)
                            {
                                let needs_ui = {
                                    let bridge = self.bridge.lock();
                                    !bridge.gpui.contains_key(&home)
                                        && !bridge.gpui_requested.contains(&home)
                                };
                                if needs_ui {
                                    self.open_gpui_window(&home, restored, source_engine);
                                }
                            }
                        }
                        Err(problem) => {
                            log::warn!("{tab} couldn't return to {home}: {problem}");
                        }
                    }
                }
            }
        }
    }
}

impl Bridge {
    pub(super) fn has_outbound_move(&self, window: &WindowId, state: &BrowserState) -> bool {
        self.tab_bindings.iter().any(|(tab, binding)| {
            binding.window == *window
                && state
                    .tab(tab.as_str())
                    .is_some_and(|listed| listed.window_id != *window)
        })
    }

    pub(super) fn retain_pending_adoptions(&mut self, state: &BrowserState) {
        self.adoption_retries.retain(|engine_tab, retry| {
            let Some(target) = self.windows.by_right(&retry.target) else {
                return false;
            };
            self.strays
                .get(target)
                .is_some_and(|stray| stray.page == *engine_tab)
                || self.tabs.by_right(engine_tab).is_some_and(|tab| {
                    self.tab_bindings
                        .get(tab)
                        .is_some_and(|binding| &binding.window != target)
                        && state
                            .tab(tab.as_str())
                            .is_some_and(|listed| &listed.window_id == target)
                })
        });
    }
}
