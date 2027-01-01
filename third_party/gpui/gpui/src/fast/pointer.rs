use crate::{
    DispatchPhase, Interactivity, MouseExitEvent, MouseMoveEvent, Overflow, StyleRefinement, Window,
};
use refineable::IsEmpty as _;

const MAX_CORRECTIONS_IN_A_ROW: u8 = 3;

#[derive(Copy, Clone, Default, Eq, PartialEq)]
pub(crate) struct HoverFlips {
    sequence: u32,
    in_a_row: u8,
}

impl HoverFlips {
    fn note(&mut self, flipped: bool, sequence: u32) -> u8 {
        if self.sequence != sequence || !flipped {
            self.in_a_row = 0;
        }
        self.sequence = sequence;
        self.in_a_row = self.in_a_row.saturating_add(flipped as u8);
        self.in_a_row
    }
}

pub(crate) fn finish_frame(window: &mut Window) {
    let state = &mut window.retained_state;
    if !std::mem::take(&mut state.hover_correction_requested) {
        state.hover_correction_sequence = state.hover_correction_sequence.wrapping_add(1);
    }
}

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

fn hover_style(interactivity: &Interactivity, group: bool) -> Option<&StyleRefinement> {
    if group {
        let group_hover = interactivity.group_hover_style.as_ref()?;
        Some(&group_hover.style)
    } else {
        interactivity.hover_style.as_deref()
    }
}

fn only_paints(style: &StyleRefinement, interactivity: &Interactivity) -> bool {
    if style.border_color.is_some() {
        let clips = |style: &StyleRefinement| {
            [style.overflow.x, style.overflow.y]
                .into_iter()
                .flatten()
                .any(|overflow| overflow != Overflow::Visible)
        };
        let state_styles = [
            interactivity.focus_style.as_deref(),
            interactivity.in_focus_style.as_deref(),
            interactivity.focus_visible_style.as_deref(),
            interactivity.active_style.as_deref(),
            hover_style(interactivity, false),
            hover_style(interactivity, true),
            interactivity
                .group_active_style
                .as_ref()
                .map(|group| &*group.style),
        ];
        if clips(&interactivity.base_style) || state_styles.into_iter().flatten().any(clips) {
            return false;
        }
    }
    let mut rest = style.clone();
    rest.visibility = None;
    rest.background = None;
    rest.border_color = None;
    rest.border_style = None;
    rest.corner_radii = Default::default();
    rest.box_shadow = None;
    rest.shadow_outside_only = None;
    rest.mouse_cursor = None;
    rest.is_empty()
}

#[cold]
#[inline(never)]
fn note_laid_out_hover(hitbox: crate::HitboxId, hovered: bool, window: &mut Window) {
    crate::fast::retained::note_hover(window, hitbox, hovered);
    let current_view = window.current_view();
    let subtrees = crate::fast::retained::enclosing_retained_subtrees(window);
    let mut asked = false;
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && !std::mem::replace(&mut asked, true) {
            crate::fast::retained::invalidate_retained_subtrees(window, &subtrees);
            cx.notify(current_view);
        }
    });
}

pub(crate) fn follow_hover(
    kept: Option<std::rc::Rc<std::cell::RefCell<crate::ElementHoverState>>>,
    interactivity: Option<&Interactivity>,
    hitbox: crate::HitboxId,
    window: &mut Window,
) {
    let state = kept.unwrap_or_else(|| {
        std::rc::Rc::new(std::cell::RefCell::new(crate::ElementHoverState {
            element: !window.last_input_was_touch() && hitbox.is_hovered(window),
            ..Default::default()
        }))
    });
    note_painted_hover(&Some(state.clone()), interactivity, false, &hitbox, window);
    let current_view = window.current_view();
    let subtrees = crate::fast::retained::enclosing_retained_subtrees(window);
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let hovered = hitbox.is_hovered(window);
        if hovered != state.borrow().element {
            state.borrow_mut().element = hovered;
            crate::fast::retained::invalidate_retained_subtrees(window, &subtrees);
            cx.notify(current_view);
        }
    });
}

pub(crate) fn note_painted_hover(
    state: &Option<std::rc::Rc<std::cell::RefCell<crate::ElementHoverState>>>,
    interactivity: Option<&Interactivity>,
    group: bool,
    hitbox: &crate::HitboxId,
    window: &mut Window,
) {
    let Some(state) = state else {
        return;
    };
    let hovered = !window.last_input_was_touch() && hitbox.is_hovered(window);
    let (was_hovered, flips) = {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let (laid_out, flips) = if group {
            (&mut state.group, &mut state.group_flips)
        } else {
            (&mut state.element, &mut state.element_flips)
        };
        let was_hovered = std::mem::replace(laid_out, hovered);
        let flipped = was_hovered != hovered && !window.last_input_was_keyboard();
        let flips = flips.note(flipped, window.retained_state.hover_correction_sequence);
        (was_hovered, flips)
    };
    let style = interactivity.and_then(|interactivity| hover_style(interactivity, group));
    let laid_out_hovered =
        was_hovered && !window.last_input_was_touch() && !window.last_input_was_keyboard();
    if laid_out_hovered != hovered
        && let Some((interactivity, style)) = interactivity.zip(style)
        && !only_paints(style, interactivity)
    {
        note_laid_out_hover(*hitbox, laid_out_hovered, window);
    }

    let state = state.clone();
    let current_view = window.current_view();
    let subtrees = crate::fast::retained::enclosing_retained_subtrees(window);
    if (1..=MAX_CORRECTIONS_IN_A_ROW).contains(&flips) && style.is_some_and(only_recolors_text) {
        window
            .retained_state
            .subtrees_dirty_next_frame
            .extend(subtrees.iter().cloned());
        window.retained_state.hover_correction_requested = true;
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
