use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ardia_engine::{BrowserEngine, EngineTabId};
use ardia_state::actions::Action;
use ardia_state::{TabId, WindowId};
use serde_json::json;

use super::{POLL, ask_and_close, nobody_waits};
use crate::close_warnings::{Warning, without_warnings};
use crate::control_ops::kit::refused;
use crate::control_ops::table::Done;
use crate::control_ops::targets::{Serving, timer};
use crate::coordinator::leaving::{Answer, ask_page, end_silent_pages};
use crate::coordinator::{AppCoordinator, LeaveState};
use crate::ipc::ControlError;

const PAGE_CLOSE_POLLS: usize = 120;
const CLOSE_WAIT: Duration = Duration::from_secs(100);

#[derive(Default)]
pub(super) struct Leaving {
    agreed: Vec<EngineTabId>,
    gone: Vec<TabId>,
}

pub(super) fn leave_and_close(
    c: &AppCoordinator,
    w: WindowId,
    serving: Serving,
    warned: Option<Warning>,
    mut leaving: Leaving,
    finish: Done,
) {
    if serving.still().is_err() {
        return finish(Err(nobody_waits(&w, false)));
    }
    let Some((tab, page)) = asks_next(c, &w, &leaving.agreed) else {
        return close_pages_then_window(c, w, serving, warned, leaving, finish);
    };
    let me = c.weak();
    c.spawn(async move {
        let stayed = asked_to_leave(&me, &w, tab, page, &mut leaving.agreed).await;
        let Some(c) = me.upgrade() else {
            return finish(Err(ControlError::new("failed", "Ardia is shutting down.")));
        };
        if c.store().snapshot().window(w.as_str()).is_none() {
            return finish(Ok(json!({ "ok": true })));
        }
        if serving.still().is_err() {
            return finish(Err(nobody_waits(&w, false)));
        }
        if stayed {
            return finish(Err(refused(format!(
                "Window {w} stayed open: closing it was canceled."
            ))));
        }
        ask_and_close(&c, w, serving, warned.as_ref(), leaving, finish);
    });
}

fn close_pages_then_window(
    c: &AppCoordinator,
    w: WindowId,
    serving: Serving,
    warned: Option<Warning>,
    mut leaving: Leaving,
    finish: Done,
) {
    let engine = c.engine().filter(|_| !leaving.agreed.is_empty());
    let closed = engine.map(|engine| (close_agreed_pages(c, &w, &engine, &leaving.agreed), engine));
    let Some((pages, engine)) = closed.filter(|(pages, _)| !pages.is_empty()) else {
        let action = Action::CloseWindow { window: w.clone() };
        let _ = without_warnings(|| c.dispatch_action(action));
        return watch_close(c, w, leaving.gone, serving, finish);
    };
    let (tabs, pages): (Vec<_>, Vec<_>) = pages.into_iter().unzip();
    leaving.gone.extend(tabs.iter().cloned());
    let me = c.weak();
    c.spawn(async move {
        log::info!("{w}: {tabs:?} agreed to close, so they go first");
        for _ in 0..PAGE_CLOSE_POLLS {
            let here = me
                .upgrade()
                .is_some_and(|c| holds_any(&c, &engine, &w, &pages));
            if !here || timer(POLL).await.is_err() {
                break;
            }
        }
        let Some(c) = me.upgrade() else {
            return finish(Err(ControlError::new("failed", "Ardia is shutting down.")));
        };
        let answered: Done = Box::new(move |answer| {
            if let Some(c) = me.upgrade() {
                for tab in &tabs {
                    if let Some(runtime) = c.bridge.lock().tab_runtime.get_mut(tab) {
                        runtime.closing = false;
                    }
                }
                c.mark_dirty();
            }
            finish(answer);
        });
        if c.store().snapshot().window(w.as_str()).is_none() {
            return answered(Ok(json!({ "ok": true })));
        }
        ask_and_close(&c, w, serving, warned.as_ref(), leaving, answered);
    });
}

fn holds_any(
    c: &AppCoordinator,
    engine: &Arc<dyn BrowserEngine>,
    window: &WindowId,
    pages: &[EngineTabId],
) -> bool {
    let Some(window) = c.engine_window(window) else {
        return false;
    };
    let profiles = c.bridge.lock().profiles.engine_profiles();
    profiles.into_iter().any(|profile| {
        engine
            .tabs_for_profile(window, profile)
            .is_ok_and(|held| held.iter().any(|page| pages.contains(page)))
    })
}

fn close_agreed_pages(
    c: &AppCoordinator,
    window: &WindowId,
    engine: &Arc<dyn BrowserEngine>,
    left: &[EngineTabId],
) -> Vec<(TabId, EngineTabId)> {
    let here = tabs_of(c, window);
    let pages: Vec<(TabId, EngineTabId)> = {
        let mut guard = c.bridge.lock();
        let bridge = &mut *guard;
        let pages = left.iter().filter_map(|page| {
            let tab = bridge
                .tabs
                .by_right(page)
                .filter(|tab| here.contains(tab))?;
            Some((tab.clone(), *page))
        });
        let pages: Vec<_> = pages.collect();
        for (tab, page) in &pages {
            bridge.runtime_mut(tab).closing = true;
            bridge.leave_states.insert(*page, LeaveState::Confirmed);
        }
        pages
    };
    for (tab, page) in &pages {
        c.retire_engine_tab(tab, *page, engine);
    }
    pages
}

async fn asked_to_leave(
    me: &Weak<AppCoordinator>,
    window: &WindowId,
    tab: TabId,
    page: EngineTabId,
    left: &mut Vec<EngineTabId>,
) -> bool {
    let Some(engine) = me.upgrade().and_then(|c| {
        c.bridge
            .lock()
            .leave_states
            .insert(page, LeaveState::Asking);
        c.engine()
    }) else {
        return true;
    };
    let mut staying = Vec::new();
    match ask_page(me, &engine, &tab, page).await {
        Answer::Leaves => left.push(page),
        Answer::Stays => staying.push(tab.clone()),
        Answer::Silent(silent) => {
            let mut silent = vec![silent];
            let closes = |c: &AppCoordinator, _: &[TabId]| tabs_of(c, window);
            let ended = end_silent_pages(me, &engine, &mut silent, &mut staying, closes).await;
            left.extend(ended.into_iter().map(|(_, page)| page));
            if let Some(c) = me.upgrade() {
                c.keep_open_questions(silent);
            }
        }
    }
    if let Some(c) = me.upgrade() {
        c.page_stays(&tab, page);
    }
    !left.contains(&page)
}

fn tabs_of(c: &AppCoordinator, window: &WindowId) -> Vec<TabId> {
    let state = c.store().snapshot();
    state
        .window(window.as_str())
        .map(|w| w.tab_ids.clone())
        .unwrap_or_default()
}

fn asks_next(
    c: &AppCoordinator,
    window: &WindowId,
    left: &[EngineTabId],
) -> Option<(TabId, EngineTabId)> {
    let engine = c.engine().filter(|engine| engine.is_started())?;
    let tabs = tabs_of(c, window);
    let pages: Vec<_> = {
        let bridge = c.bridge.lock();
        tabs.into_iter()
            .filter_map(|tab| bridge.tabs.by_left(&tab).map(|page| (tab.clone(), *page)))
            .collect()
    };
    pages.into_iter().find(|(_, page)| {
        !left.contains(page)
            && engine
                .tab_info(*page)
                .is_ok_and(|info| info.asks_before_leaving)
    })
}

fn closing_tabs(c: &AppCoordinator, window: &WindowId, gone: &[TabId]) -> bool {
    let state = c.store().snapshot();
    let Some(w) = state.window(window.as_str()) else {
        return false;
    };
    let engine_window = c.engine_window(window);
    let bridge = c.bridge.lock();
    engine_window.is_some_and(|e| bridge.closing_windows.contains_key(&e))
        || w.tab_ids
            .iter()
            .any(|t| bridge.runtime(t).closing && !gone.contains(t))
}

pub(super) fn watch_close(
    c: &AppCoordinator,
    window: WindowId,
    gone: Vec<TabId>,
    serving: Serving,
    done: Done,
) {
    let started = Instant::now();
    c.spawn(async move {
        loop {
            let Some(coordinator) = serving.coordinator() else {
                return done(Err(ControlError::new("failed", "Ardia is shutting down.")));
            };
            if coordinator
                .store()
                .snapshot()
                .window(window.as_str())
                .is_none()
            {
                return done(Ok(json!({ "ok": true })));
            }
            if !closing_tabs(&coordinator, &window, &gone) {
                return done(Err(refused(format!(
                    "Window {window} stayed open: closing it was canceled."
                ))));
            }
            if !serving.serving() {
                return done(Err(ControlError::new(
                    "failed",
                    crate::control_ops::targets::STOPPED,
                )));
            }
            drop(coordinator);
            if started.elapsed() > CLOSE_WAIT {
                return done(Err(ControlError::new(
                    "failed",
                    format!("Window {window} is still asking whether to close."),
                )));
            }
            let _ = timer(POLL).await;
        }
    });
}
