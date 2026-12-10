use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::settings::Settings;

use crate::look::Look;
use crate::window::chrome::Chrome;

#[derive(Clone)]
pub struct ChromeLook {
    pub look: Rc<Look>,
    pub settings: Arc<Settings>,
    pub minimalism: bool,
}

impl ChromeLook {
    pub fn of(c: &Chrome) -> ChromeLook {
        ChromeLook {
            look: Rc::new(c.look.clone()),
            settings: Arc::clone(&c.state.settings),
            minimalism: crate::sidebar::row_look::quiet(c),
        }
    }

    fn matches(&self, c: &Chrome) -> bool {
        self.minimalism == crate::sidebar::row_look::quiet(c)
            && Arc::ptr_eq(&self.settings, &c.state.settings)
            && self.look.same(c.look)
    }
}

thread_local! {
    static LOOKS: RefCell<Vec<(gpui::WindowId, ChromeLook)>> = const { RefCell::new(Vec::new()) };
}

pub fn note(window: gpui::WindowId, c: &Chrome) {
    LOOKS.with_borrow_mut(
        |looks| match looks.iter().position(|(known, _)| *known == window) {
            Some(at) if looks[at].1.matches(c) => {
                let latest = looks.remove(at);
                looks.push(latest);
            }
            Some(at) => {
                looks.remove(at);
                looks.push((window, ChromeLook::of(c)));
            }
            None => looks.push((window, ChromeLook::of(c))),
        },
    );
}

pub fn forget(window: gpui::WindowId) {
    LOOKS.with_borrow_mut(|looks| looks.retain(|(known, _)| *known != window));
}

pub fn of(window: gpui::WindowId) -> Option<ChromeLook> {
    LOOKS.with_borrow(|looks| {
        looks
            .iter()
            .find(|(known, _)| *known == window)
            .or_else(|| looks.last())
            .map(|(_, look)| look.clone())
    })
}
