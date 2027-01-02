use std::collections::BTreeSet;

use gpui::{
    AnyElement, App, DispatchPhase, Global, IntoElement, MouseMoveEvent, Styled, Window, canvas,
};
use theme::layout::PEEK_EDGE_STRIP;

use crate::sidebar::edge_peek::{EDGE_REACH, PointerWatch, at_reveal_edge};

#[derive(Clone, Copy, Debug)]
pub(crate) enum EdgeStep {
    Reached,
    Heard,
    Unwatched,
    Disabled,
    PageHeld,
    BelievedOn,
}

impl EdgeStep {
    fn field(self, after_command_bar: bool) -> &'static str {
        let [before, after] = match self {
            EdgeStep::Reached => [
                "sidebar_edge_reached_before_command_bar",
                "sidebar_edge_reached_after_command_bar",
            ],
            EdgeStep::Heard => [
                "sidebar_edge_heard_before_command_bar",
                "sidebar_edge_heard_after_command_bar",
            ],
            EdgeStep::Unwatched => [
                "sidebar_edge_unwatched_before_command_bar",
                "sidebar_edge_unwatched_after_command_bar",
            ],
            EdgeStep::Disabled => [
                "sidebar_edge_disabled_before_command_bar",
                "sidebar_edge_disabled_after_command_bar",
            ],
            EdgeStep::PageHeld => [
                "sidebar_edge_page_held_before_command_bar",
                "sidebar_edge_page_held_after_command_bar",
            ],
            EdgeStep::BelievedOn => [
                "sidebar_edge_believed_on_before_command_bar",
                "sidebar_edge_believed_on_after_command_bar",
            ],
        };
        if after_command_bar { after } else { before }
    }
}

#[derive(Default)]
struct Launch {
    command_bar_opened: bool,
    counted: BTreeSet<&'static str>,
}

impl Global for Launch {}

pub(crate) fn note_command_bar(cx: &mut App) {
    let noted = cx
        .try_global::<Launch>()
        .is_some_and(|launch| launch.command_bar_opened);
    if !noted {
        cx.default_global::<Launch>().command_bar_opened = true;
    }
}

pub(crate) fn note(step: EdgeStep, cx: &mut App) {
    let launch = cx.try_global::<Launch>();
    let field = step.field(launch.is_some_and(|launch| launch.command_bar_opened));
    if launch.is_some_and(|launch| launch.counted.contains(field))
        || telemetry::counts::consent_in_scope().is_none()
    {
        return;
    }
    cx.default_global::<Launch>().counted.insert(field);
    telemetry::counts::count(field);
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NearEdge {
    column: PointerWatch,
    watched: bool,
}

impl NearEdge {
    pub(crate) fn new(trailing: bool, width: f32, height: f32, watched: bool) -> Self {
        NearEdge {
            column: PointerWatch {
                holding: false,
                band: EDGE_REACH,
                hold_width: 0.0,
                trailing,
                width,
                height,
            },
            watched,
        }
    }

    pub(crate) fn listen(self, window: &mut Window) {
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let (x, y) = crate::scale::logical_point(event.position);
            if !self.column.over(x, y) {
                return;
            }
            note(EdgeStep::Reached, cx);
            if !self.watched
                && at_reveal_edge(x, self.column.trailing, self.column.width, PEEK_EDGE_STRIP)
            {
                note(EdgeStep::Unwatched, cx);
            }
        });
    }

    pub(crate) fn element(self) -> AnyElement {
        canvas(|_, _, _| {}, move |_, _, window, _| self.listen(window))
            .absolute()
            .size_0()
            .into_any_element()
    }
}
