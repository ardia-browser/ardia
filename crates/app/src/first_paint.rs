use std::collections::HashMap;
use std::time::{Duration, Instant};

use engine::{EngineBackend, PageFrame};
use serde_json::Value;
use state::{TabId, WindowId};
use ui::window::switch_hold::SWITCH_HOLD_TIMEOUT;

use crate::coordinator::AppCoordinator;

const FIRST_PAINT_LIMIT: Duration = SWITCH_HOLD_TIMEOUT.saturating_mul(2);

const PAGE_PAINTED_SCRIPT: &str = r#"if (performance.getEntriesByName("first-contentful-paint").length > 0) return post("result", "true"); if (/^(text\/html|application\/xhtml\+xml)$/.test(document.contentType) || document.readyState !== "complete") return post("result", "false"); requestAnimationFrame(() => requestAnimationFrame(() => post("result", "true")));"#;

#[derive(Default)]
pub(crate) struct FirstPaintWaits(HashMap<TabId, FirstPaintWait>);

struct FirstPaintWait {
    since: Instant,
    asking: bool,
}

impl FirstPaintWait {
    fn lasts_at(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < FIRST_PAINT_LIMIT
    }
}

impl FirstPaintWaits {
    fn start(&mut self, tab: TabId, since: Instant) {
        self.0.retain(|_, wait| wait.lasts_at(since));
        let asking = false;
        self.0.insert(tab, FirstPaintWait { since, asking });
    }

    fn lasts(&self, tab: &TabId, now: Instant) -> bool {
        self.0.get(tab).is_some_and(|wait| wait.lasts_at(now))
    }

    fn read(&mut self, tab: &TabId, now: Instant) -> Option<bool> {
        let wait = self.0.get_mut(tab).filter(|wait| wait.lasts_at(now))?;
        Some(!std::mem::replace(&mut wait.asking, true))
    }

    fn answer(&mut self, tab: &TabId, painted: bool) {
        if painted {
            self.end(tab);
        } else if let Some(wait) = self.0.get_mut(tab) {
            wait.asking = false;
        }
    }

    pub(crate) fn end(&mut self, tab: &TabId) {
        self.0.remove(tab);
    }
}

impl AppCoordinator {
    pub(crate) fn await_first_paint(&self, window: &WindowId, tab: &TabId) {
        let in_front = self
            .store()
            .snapshot()
            .active_tab(window.as_str())
            .is_some_and(|active| active.id == *tab);
        if self.backend() != EngineBackend::Mac || !in_front {
            return;
        }
        let since = self.clock_now();
        self.bridge
            .lock()
            .first_paint_waits
            .start(tab.clone(), since);
    }

    pub(crate) fn awaits_first_paint(&self, tab: &TabId) -> bool {
        let now = self.clock_now();
        self.bridge.lock().first_paint_waits.lasts(tab, now)
    }

    pub(crate) fn undrawn_until_first_paint(&self, tab: &TabId, frame: PageFrame) -> PageFrame {
        let now = self.clock_now();
        let Some(ask) = self.bridge.lock().first_paint_waits.read(tab, now) else {
            return frame;
        };
        if ask {
            self.ask_for_first_paint(tab);
        }
        PageFrame {
            mark: 0,
            widget_hidden: true,
        }
    }

    fn ask_for_first_paint(&self, tab: &TabId) {
        let reply = self.evaluate_page(tab, PAGE_PAINTED_SCRIPT);
        let app = self.weak();
        let tab = tab.clone();
        self.spawn(async move {
            let painted = reply.await == Some(Value::Bool(true));
            if let Some(app) = app.upgrade() {
                app.bridge.lock().first_paint_waits.answer(&tab, painted);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_order_of_reads_answers_time_and_leaving_asks_one_question_at_a_time_and_ends_for_good()
    {
        const STEPS: u32 = 7;
        let tab = TabId::new("link");
        let start = Instant::now();
        for order in 0..5_u32.pow(STEPS) {
            let mut waits = FirstPaintWaits::default();
            waits.start(tab.clone(), start);
            let (mut now, mut over, mut asking) = (start, false, false);
            for step in 0..STEPS {
                match order / 5_u32.pow(step) % 5 {
                    0 => {
                        let waiting = !over && now - start < FIRST_PAINT_LIMIT;
                        assert_eq!(waits.read(&tab, now), waiting.then_some(!asking), "{order}");
                        asking |= waiting;
                    }
                    reply @ (1 | 2) if asking => {
                        waits.answer(&tab, reply == 1);
                        over |= reply == 1;
                        asking = false;
                    }
                    3 => now += FIRST_PAINT_LIMIT / 2,
                    4 => {
                        waits.end(&tab);
                        over = true;
                    }
                    _ => {}
                }
                let waiting = !over && now - start < FIRST_PAINT_LIMIT;
                assert_eq!(waits.lasts(&tab, now), waiting, "{order}");
            }
        }
    }
}
