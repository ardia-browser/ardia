use std::sync::Arc;

use engine::BrowserEngine;
use state::{Action, TabId};

use super::{SleepVeto, engine_veto, is_awake_engine_tab, slept_past_soft_keeps};
use crate::coordinator::AppCoordinator;

pub(super) enum SleepAnswer {
    Slept { past_soft_keeps: bool },
    Kept(Option<SleepVeto>),
}

pub(super) struct SleepBatch<'a> {
    app: &'a AppCoordinator,
    engine: Option<Arc<dyn BrowserEngine>>,
    chromium: Vec<TabId>,
    slept_webkit: bool,
}

impl<'a> SleepBatch<'a> {
    pub(super) fn new(app: &'a AppCoordinator) -> Self {
        Self {
            app,
            engine: app.engine().filter(|engine| engine.is_started()),
            chromium: Vec::new(),
            slept_webkit: false,
        }
    }

    pub(super) fn ask(&mut self, tab: &TabId, seconds: f64, unused: bool) -> Option<SleepAnswer> {
        let state = self.app.store().snapshot();
        let page = {
            let bridge = self.app.bridge.lock();
            if !is_awake_engine_tab(&bridge, &state, tab) {
                return None;
            }
            let page = bridge.tabs.by_left(tab).copied();
            if page.is_none() && !bridge.webkit.stores.contains_key(tab) {
                return None;
            }
            page
        };
        let Some(page) = page else {
            if let Err(veto) = self.app.sleep_hidden_webkit(tab) {
                return Some(SleepAnswer::Kept(Some(veto)));
            }
            self.slept_webkit = true;
            return Some(SleepAnswer::Slept {
                past_soft_keeps: false,
            });
        };
        let engine = self.engine.as_ref()?;
        let answer = if unused {
            engine
                .sleep_if_unused(page, seconds)
                .or_else(|_| engine.sleep_if_hidden(page, seconds))
        } else {
            engine.sleep_if_hidden(page, seconds)
        };
        let Ok(kept_by) = answer else {
            return Some(SleepAnswer::Kept(None));
        };
        let past_soft_keeps = unused && slept_past_soft_keeps(&kept_by);
        if !kept_by.is_empty() && !past_soft_keeps {
            return Some(SleepAnswer::Kept(engine_veto(&kept_by)));
        }
        self.app.bridge.lock().runtime_mut(tab).applied_mut().asleep = true;
        self.app.suspend_media_for_discard(tab);
        self.chromium.push(tab.clone());
        Some(SleepAnswer::Slept { past_soft_keeps })
    }

    pub(super) fn finish(self) {
        if !self.chromium.is_empty() {
            self.app.dispatch_quietly(Action::SleepTabs {
                tabs: self.chromium,
            });
        } else if !self.slept_webkit {
            return;
        }
        self.app.schedule_memory_trim();
    }
}
