pub use ardia_webkit::page::*;

#[cfg(test)]
thread_local! {
    static OPENED_SPECS: std::cell::RefCell<Vec<(ardia_state::TabId, String, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn take_opened_specs() -> Vec<(ardia_state::TabId, String, bool)> {
    OPENED_SPECS.with(|specs| std::mem::take(&mut *specs.borrow_mut()))
}

pub fn open(spec: PageSpec) -> Option<ardia_engine::NativeViewHandle> {
    #[cfg(test)]
    OPENED_SPECS.with(|specs| {
        specs
            .borrow_mut()
            .push((spec.tab.clone(), spec.url.clone(), spec.private));
    });
    super::host::install();
    ardia_webkit::page::open(spec)
}

#[cfg(test)]
mod tests {
    use super::PaintMark;
    use ardia_state::TabId;
    use ardia_ui::window::switch_hold::{SWITCH_HOLD_MAX, Settled, begin};

    fn painted_and_hidden() -> PaintMark {
        let mut mark = PaintMark::default();
        let showing = mark.shown();
        mark.presented(showing);
        mark.hidden();
        mark
    }

    #[test]
    fn switching_onto_a_hidden_web_view_holds_until_it_presents_or_the_limit() {
        let now = std::time::Instant::now();
        let (outgoing, incoming) = (TabId::new("chromium"), TabId::new("webkit"));
        for never_shown in [true, false] {
            let mut mark = if never_shown {
                PaintMark::default()
            } else {
                painted_and_hidden()
            };
            let hold = begin(
                std::slice::from_ref(&outgoing),
                std::slice::from_ref(&incoming),
                true,
                Some(mark.frame(true)),
                now,
            )
            .expect("a hidden web view is held");
            assert_eq!(hold.settle(Some(mark.frame(true)), now), Settled::Holding);
            let showing = mark.shown();
            assert_eq!(hold.settle(Some(mark.frame(false)), now), Settled::Holding);
            assert_eq!(
                hold.settle(Some(mark.frame(false)), now + SWITCH_HOLD_MAX),
                Settled::TimedOut
            );
            mark.presented(showing);
            assert_eq!(hold.settle(Some(mark.frame(false)), now), Settled::Drawn);
        }
    }

    #[test]
    fn a_web_view_still_on_screen_is_never_held() {
        let mut mark = PaintMark::default();
        let showing = mark.shown();
        mark.presented(showing);
        let now = std::time::Instant::now();
        assert_eq!(
            begin(
                &[TabId::new("a")],
                &[TabId::new("b")],
                true,
                Some(mark.frame(false)),
                now
            ),
            None
        );
    }
}
