use crate::{DispatchPhase, MouseExitEvent, StyleRefinement, Window};

const MAX_CORRECTIONS_IN_A_ROW: u8 = 3;

fn only_recolors_text(style: &StyleRefinement) -> bool {
    if style.text.color.is_none() {
        return false;
    }
    let mut rest = style.clone();
    rest.text.color = None;
    rest.background = None;
    rest.border_color = None;
    rest.opacity = None;
    rest == StyleRefinement::default()
}

pub(crate) fn note_painted_hover(
    state: &Option<std::rc::Rc<std::cell::RefCell<crate::ElementHoverState>>>,
    style: Option<&StyleRefinement>,
    group: bool,
    hitbox: &crate::HitboxId,
    window: &mut Window,
) {
    let Some(state) = state else {
        return;
    };
    let hovered = !window.last_input_was_touch() && hitbox.is_hovered(window);
    let flips = {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let (laid_out, flips) = if group {
            (&mut state.group, &mut state.group_flips)
        } else {
            (&mut state.element, &mut state.element_flips)
        };
        *flips = if std::mem::replace(laid_out, hovered) == hovered {
            0
        } else {
            flips.saturating_add(1)
        };
        *flips
    };

    let state = state.clone();
    let current_view = window.current_view();
    let subtrees = crate::fast::retained::enclosing_retained_subtrees(window);
    if (1..=MAX_CORRECTIONS_IN_A_ROW).contains(&flips) && style.is_some_and(only_recolors_text) {
        window
            .retained_state
            .subtrees_dirty_next_frame
            .extend(subtrees.iter().cloned());
        window.request_animation_frame();
    }
    window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let was_hovered = {
            let mut state = state.borrow_mut();
            let hovered = if group {
                &mut state.group
            } else {
                &mut state.element
            };
            std::mem::replace(hovered, false)
        };
        if was_hovered {
            crate::fast::retained::invalidate_retained_subtrees(window, &subtrees);
            cx.notify(current_view);
        }
    });
}
