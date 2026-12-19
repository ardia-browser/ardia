use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct PanelIn {
    pub section: Section,
    pub filter: Option<crate::library::MediaKind>,
    pub page_at: Option<std::time::Instant>,
    pub down: bool,
    pub content_at: Option<std::time::Instant>,
    pub view: ardia_state::settings::LibraryView,
    pub scope: Option<ardia_state::ProfileId>,
    pub edge: crate::library::motion::Fade,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entered {
    pub opacity: f32,
    pub shift: f32,
    pub edge: f32,
    pub moving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub section: Section,
    pub filter: Option<crate::library::MediaKind>,
    pub view: ardia_state::settings::LibraryView,
    pub scope: Option<ardia_state::ProfileId>,
    pub scrolled: bool,
}

crate::window::forget::window_state! {
    pub(super) static PANEL_IN: HashMap<String, PanelIn>;
}

pub fn entered(window: &str, seen: Seen, now: std::time::Instant, still: bool) -> Entered {
    use crate::library::motion::Fade;
    PANEL_IN.with(|cell| {
        let mut panels = cell.borrow_mut();
        let start = (!still).then_some(now);
        if let Some(state) = panels.get_mut(window) {
            step_panel(state, seen, now, start, still);
            return entered_at(state, now);
        }
        let state = PanelIn {
            section: seen.section,
            filter: seen.filter,
            page_at: None,
            down: true,
            content_at: None,
            view: seen.view,
            scope: seen.scope,
            edge: Fade::new(seen.scrolled),
        };
        let shown = entered_at(&state, now);
        panels.insert(window.to_owned(), state);
        shown
    })
}

fn step_panel(
    state: &mut PanelIn,
    seen: Seen,
    now: std::time::Instant,
    start: Option<std::time::Instant>,
    still: bool,
) {
    if state.section != seen.section {
        state.down = seen.section.order() > state.section.order();
        state.section = seen.section;
        state.page_at = start;
        state.content_at = None;
    } else if state.filter != seen.filter || state.view != seen.view || state.scope != seen.scope {
        state.content_at = start;
    }
    state.filter = seen.filter;
    state.view = seen.view;
    if state.scope != seen.scope {
        state.scope = seen.scope;
    }
    state.edge.set(seen.scrolled, now, still);
}

fn entered_at(state: &PanelIn, now: std::time::Instant) -> Entered {
    use crate::library::motion::{PAGE_SHIFT, content_in, page_in};
    let page = page_in(state.page_at, now);
    let content = content_in(state.content_at, now);
    let (edge, edging) = state.edge.value(now);
    let sign = if state.down { 1.0 } else { -1.0 };
    Entered {
        opacity: page.min(content),
        shift: sign * PAGE_SHIFT * (1.0 - page),
        edge,
        moving: page < 1.0 || content < 1.0 || edging,
    }
}
