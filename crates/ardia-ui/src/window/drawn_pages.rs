use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::{TabId, WindowId};
use gpui::{NativeView, Subscription, Window};

use crate::host::UiHost;

#[derive(Default)]
struct Pages {
    drawn: Vec<TabId>,
    told: Vec<TabId>,
    leaving: Vec<NativeView>,
}

#[derive(Clone, Default)]
pub(crate) struct DrawnPages(Rc<RefCell<Pages>>);

impl DrawnPages {
    pub(super) fn note(&self, mut drawn: Vec<TabId>) {
        drawn.sort_unstable();
        drawn.dedup();
        self.0.borrow_mut().drawn = drawn;
    }

    pub(super) fn shows(&self, tab: &TabId) -> bool {
        self.0.borrow().drawn.contains(tab)
    }

    pub(super) fn keep_until_off_screen(&self, views: Vec<NativeView>) {
        self.0.borrow_mut().leaving.extend(views);
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.0.borrow().leaving.len()
    }

    fn changed(&self) -> bool {
        let pages = self.0.borrow();
        pages.drawn != pages.told
    }

    fn take(&self) -> Vec<TabId> {
        let mut pages = self.0.borrow_mut();
        pages.told = pages.drawn.clone();
        pages.told.clone()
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
        if !self.changed() {
            return;
        }
        if window.native_view_placements_shown() {
            let left = std::mem::take(&mut self.0.borrow_mut().leaving);
            drop(left);
            host.pages_on_screen(id, self.take());
            return;
        }
        let (pages, host, id) = (self.clone(), Arc::clone(host), id.clone());
        window.on_next_frame(move |window, _| pages.tell(&host, &id, window));
    }
}
