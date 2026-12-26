use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::{TabId, WindowId};
use gpui::{NativeView, Subscription, Window};

use crate::host::UiHost;

struct Pages<V> {
    drawn: Vec<TabId>,
    maybe_shown: Vec<TabId>,
    told: Vec<TabId>,
    leaving: Vec<(TabId, V)>,
}

impl<V> Default for Pages<V> {
    fn default() -> Self {
        Self {
            drawn: Vec::new(),
            maybe_shown: Vec::new(),
            told: Vec::new(),
            leaving: Vec::new(),
        }
    }
}

impl<V> Pages<V> {
    fn note(&mut self, mut drawn: Vec<TabId>) {
        drawn.sort_unstable();
        drawn.dedup();
        self.maybe_shown.extend(drawn.iter().cloned());
        self.maybe_shown.sort_unstable();
        self.maybe_shown.dedup();
        self.drawn = drawn;
    }

    fn waits(&self) -> bool {
        self.maybe_shown != self.drawn || !self.leaving.is_empty()
    }

    fn settle(&mut self) -> Vec<(TabId, V)> {
        self.maybe_shown = self.drawn.clone();
        let drawn = &self.drawn;
        self.leaving
            .extract_if(.., |(tab, _)| !drawn.contains(tab))
            .collect()
    }

    fn report(&mut self) -> Option<Vec<TabId>> {
        (self.told != self.maybe_shown).then(|| {
            self.told = self.maybe_shown.clone();
            self.told.clone()
        })
    }
}

#[derive(Clone, Default)]
pub(crate) struct DrawnPages(Rc<RefCell<Pages<NativeView>>>);

impl DrawnPages {
    pub(super) fn note(&self, drawn: Vec<TabId>) {
        self.0.borrow_mut().note(drawn);
    }

    pub(super) fn may_show(&self, tab: &TabId) -> bool {
        self.0.borrow().maybe_shown.contains(tab)
    }

    pub(super) fn keep_until_off_screen(&self, views: Vec<(TabId, NativeView)>) {
        self.0.borrow_mut().leaving.extend(views);
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.0.borrow().leaving.len()
    }

    pub(super) fn tell_when_shown(
        &self,
        host: &Arc<dyn UiHost>,
        id: &WindowId,
        window: &Window,
    ) -> Subscription {
        let (pages, host, id) = (self.clone(), Arc::clone(host), id.clone());
        window.on_frame_presented(move |_, window, _| pages.tell(&host, &id, window))
    }

    fn tell(&self, host: &Arc<dyn UiHost>, id: &WindowId, window: &Window) {
        if window.native_view_placements_shown() {
            let left = self.0.borrow_mut().settle();
            drop(left);
        }
        let report = self.0.borrow_mut().report();
        if let Some(shown) = report {
            host.pages_on_screen(id, shown);
        }
        if self.0.borrow().waits() {
            let (pages, host, id) = (self.clone(), Arc::clone(host), id.clone());
            window.on_next_frame(move |window, _| pages.tell(&host, &id, window));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Show(usize),
        Close(usize),
        Draw,
        Appear,
        Tick,
    }

    const STEPS: [Step; 9] = [
        Step::Show(0),
        Step::Show(1),
        Step::Show(2),
        Step::Close(0),
        Step::Close(1),
        Step::Close(2),
        Step::Draw,
        Step::Appear,
        Step::Tick,
    ];

    #[derive(Default)]
    struct Screen {
        pages: Pages<usize>,
        closed: [bool; 3],
        active: Option<usize>,
        waiting: Vec<Option<usize>>,
        visible: Option<usize>,
        told: Vec<TabId>,
    }

    fn tab(index: usize) -> TabId {
        TabId::new(format!("t{index}"))
    }

    impl Screen {
        fn tell(&mut self) {
            if self.waiting.is_empty() {
                self.pages.settle();
            }
            if let Some(told) = self.pages.report() {
                self.told = told;
            }
        }

        fn take(&mut self, step: Step) {
            match step {
                Step::Show(index) if !self.closed[index] => self.active = Some(index),
                Step::Close(index) if !self.closed[index] => {
                    self.closed[index] = true;
                    if self.pages.maybe_shown.contains(&tab(index)) {
                        self.pages.leaving.push((tab(index), index));
                    }
                    if self.active == Some(index) {
                        self.active = (0..3).find(|other| !self.closed[*other]);
                    }
                }
                Step::Draw => {
                    self.pages.note(self.active.map(tab).into_iter().collect());
                    self.waiting.push(self.active);
                    self.tell();
                }
                Step::Appear => {
                    if let Some(newest) = self.waiting.pop() {
                        self.visible = newest;
                        self.waiting.clear();
                    }
                }
                Step::Tick => self.tell(),
                Step::Show(_) | Step::Close(_) => {}
            }
        }

        fn check(&self, path: &[Step]) {
            let Some(visible) = self.visible else {
                return;
            };
            let kept = self
                .pages
                .leaving
                .iter()
                .any(|(_, index)| *index == visible);
            assert!(
                !self.closed[visible] || kept,
                "the page on screen lost its view: {path:?}"
            );
            assert!(
                self.told.contains(&tab(visible)),
                "the app thinks the page on screen is gone: {path:?}"
            );
        }
    }

    fn replay(path: &[Step]) -> Screen {
        let mut screen = Screen::default();
        for step in [Step::Show(0), Step::Draw, Step::Appear, Step::Tick] {
            screen.take(step);
        }
        for (at, step) in path.iter().enumerate() {
            screen.take(*step);
            screen.check(&path[..=at]);
        }
        screen
    }

    #[test]
    fn no_order_of_switching_closing_and_drawing_drops_the_page_on_screen() {
        const LENGTH: u32 = 6;
        for number in 0..STEPS.len().pow(LENGTH) {
            let mut rest = number;
            let path: Vec<Step> = (0..LENGTH)
                .map(|_| {
                    let step = STEPS[rest % STEPS.len()];
                    rest /= STEPS.len();
                    step
                })
                .collect();
            let mut screen = replay(&path);
            for step in [Step::Draw, Step::Appear, Step::Tick] {
                screen.take(step);
            }
            assert!(!screen.pages.waits(), "a closed page stays: {path:?}");
            assert_eq!(
                screen.told,
                screen.active.map(tab).into_iter().collect::<Vec<_>>(),
                "{path:?}"
            );
        }
    }
}
