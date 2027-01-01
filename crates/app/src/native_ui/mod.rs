#[path = "shell.rs"]
pub(crate) mod shell_shared;
pub use crate::platform::shell;

pub use shell::{Opening, move_to_trash, open_file_path, reveal_path};

pub(crate) use crate::platform::native_ui as platform;

pub use platform::file_icon_png;

pub const PICKS_AFTER_CLOSE: &str = "menu_picks_after_close";

pub fn picked(ids: &[String], chosen: isize) -> Option<String> {
    usize::try_from(chosen)
        .ok()
        .and_then(|at| ids.get(at).cloned())
}

pub fn after_menu_actions(
    later: impl FnOnce(Box<dyn FnOnce() + Send>),
    read: Box<dyn FnOnce() + Send>,
) {
    later(read);
}

pub use crate::popup_host::popup_menu;

#[derive(Clone, Copy)]
pub struct ScreenRoom {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

pub fn fitted_menu_corner(pointer: (f64, f64), menu: (f64, f64), room: ScreenRoom) -> (f64, f64) {
    let top = pointer.1.max((room.bottom + menu.1).min(room.top));
    let widest = (room.right - menu.0).max(room.left);
    let beside = [(pointer.0 + 1.).max(room.left), pointer.0 - menu.0 - 1.]
        .into_iter()
        .find(|left| (room.left..=widest).contains(left));
    let left = beside
        .filter(|_| top > pointer.1)
        .unwrap_or(pointer.0.min(widest));
    (left, top)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trashed {
    NotMoved,
    Moved { landed: Option<std::path::PathBuf> },
}

impl Trashed {
    pub fn moved(&self) -> bool {
        matches!(self, Trashed::Moved { .. })
    }
}

pub type MoveToTrash = fn(&str) -> Trashed;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::{ScreenRoom, after_menu_actions, fitted_menu_corner, picked};

    const ROOM: ScreenRoom = ScreenRoom {
        left: 0.,
        bottom: 80.,
        right: 1440.,
        top: 875.,
    };

    type Queue = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

    fn drain(queue: &Queue) {
        loop {
            let next = queue.borrow_mut().pop_front();
            match next {
                Some(work) => work(),
                None => break,
            }
        }
    }

    #[test]
    fn a_submenu_pick_appkit_sends_after_the_menu_closes_still_answers() {
        let queue: Queue = Rc::default();
        let chosen = Arc::new(AtomicIsize::new(-1));
        let ids = vec!["copy".to_owned(), "reopenAtPin".to_owned()];
        let late = Arc::clone(&chosen);
        queue
            .borrow_mut()
            .push_back(Box::new(move || late.store(1, Ordering::SeqCst)));
        let answer: Arc<Mutex<Option<Option<String>>>> = Arc::default();
        let read = {
            let answer = Arc::clone(&answer);
            Box::new(move || {
                *answer.lock().unwrap() = Some(picked(&ids, chosen.load(Ordering::SeqCst)))
            })
        };
        let pending = Rc::clone(&queue);
        after_menu_actions(move |work| pending.borrow_mut().push_back(work), read);
        assert_eq!(
            *answer.lock().unwrap(),
            None,
            "the pick waits for a later turn"
        );
        drain(&queue);
        assert_eq!(
            *answer.lock().unwrap(),
            Some(Some("reopenAtPin".to_owned())),
            "the action AppKit queued while the submenu closed counts"
        );
    }

    #[test]
    fn a_dismissed_menu_answers_nothing() {
        assert_eq!(picked(&["a".to_owned()], -1), None);
        assert_eq!(picked(&["a".to_owned()], 3), None);
        assert_eq!(picked(&["a".to_owned()], 0).as_deref(), Some("a"));
    }

    #[test]
    fn a_menu_opened_near_the_bottom_of_the_screen_moves_up_until_it_fits() {
        assert_eq!(
            fitted_menu_corner((120., 300.), (220., 470.), ROOM),
            (121., 550.)
        );
        assert_eq!(
            fitted_menu_corner((120., 81.), (220., 470.), ROOM),
            (121., 550.)
        );
    }

    #[test]
    fn a_menu_that_fits_opens_at_the_pointer() {
        assert_eq!(
            fitted_menu_corner((120., 700.), (220., 470.), ROOM),
            (120., 700.)
        );
        assert_eq!(
            fitted_menu_corner((1220., 550.), (220., 470.), ROOM),
            (1220., 550.)
        );
        assert_eq!(
            fitted_menu_corner((-4., 890.), (220., 470.), ROOM),
            (-4., 890.)
        );
    }

    #[test]
    fn a_menu_opened_near_the_right_edge_moves_left_until_it_fits() {
        assert_eq!(
            fitted_menu_corner((1400., 700.), (220., 470.), ROOM),
            (1220., 700.)
        );
    }

    #[test]
    fn a_menu_that_moves_up_stays_beside_the_pointer_so_a_release_picks_no_row() {
        for x in [0., 120., 1219., 1220., 1221., 1439.] {
            let (left, top) = fitted_menu_corner((x, 100.), (220., 470.), ROOM);
            assert!(
                left > x || left + 220. < x,
                "{x} is over the menu at {left}"
            );
            assert!(left >= ROOM.left && left + 220. <= ROOM.right);
            assert_eq!(top, 550.);
        }
        let left_dock = ScreenRoom { left: 80., ..ROOM };
        for x in [20., 60., 78., 79., 80.] {
            let (left, _) = fitted_menu_corner((x, 100.), (220., 470.), left_dock);
            assert!(left > x && left >= 80., "{x} is over the menu at {left}");
        }
    }

    #[test]
    fn a_menu_taller_or_wider_than_the_screen_keeps_its_top_left_on_screen() {
        assert_eq!(
            fitted_menu_corner((1400., 300.), (2000., 1200.), ROOM),
            (0., 875.)
        );
    }

    #[test]
    fn a_menu_on_a_screen_left_of_or_below_the_main_one_fits_that_screen() {
        let room = ScreenRoom {
            left: -1920.,
            bottom: -1080.,
            right: 0.,
            top: -25.,
        };
        assert_eq!(
            fitted_menu_corner((-100., -1000.), (220., 470.), room),
            (-321., -610.)
        );
    }
}
