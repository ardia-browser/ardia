use gpui::{
    AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled,
    Window, div,
};
use state::GroupId;

use super::motion::{group_ui, unhover_on_mount};
use super::{CHEVRON_BOX, glyphs};

#[derive(IntoElement)]
pub(super) struct Chevron {
    pub(super) group: GroupId,
    pub(super) open: bool,
    pub(super) color: Hsla,
}

#[cfg(test)]
thread_local! {
    pub(crate) static CHEVRON_DRAWN: std::cell::RefCell<std::collections::HashMap<GroupId, f32>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn disclosure(color: Hsla, open: f32) -> AnyElement {
    glyphs::turned(
        glyphs::CHEVRON_DOWN,
        CHEVRON_BOX,
        color,
        gpui::turns(-0.25 * (1.0 - open)),
    )
    .into_any_element()
}

impl RenderOnce for Chevron {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (open, moving) = group_ui(window, cx).open(&self.group, self.open);
        if moving {
            window.request_animation_frame();
        }
        #[cfg(test)]
        CHEVRON_DRAWN.with(|drawn| drawn.borrow_mut().insert(self.group.clone(), open));
        let group = self.group;
        div()
            .flex_none()
            .debug_selector(move || format!("group-chevron:{group}"))
            .child(disclosure(self.color, open))
    }
}

pub(crate) fn lead_layers(icon: Div, chevron: Div) -> Div {
    div().relative().flex_none().child(icon).child(
        chevron
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center(),
    )
}

#[derive(IntoElement)]
pub(super) struct HeaderLead {
    pub(super) hover_key: GroupId,
    pub(super) icon: AnyElement,
    pub(super) chevron: Chevron,
}

impl RenderOnce for HeaderLead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        unhover_on_mount(&self.hover_key, window, cx);
        let ui = group_ui(window, cx);
        let hovered = ui.innermost(&self.hover_key);
        let (shown, moving) = ui.box_opacity(&self.hover_key, hovered);
        if moving {
            window.request_animation_frame();
        }
        let group = self.chevron.group.clone();
        lead_layers(
            div().opacity(1.0 - shown).child(self.icon),
            div()
                .opacity(shown)
                .children((shown > 0.0).then_some(self.chevron)),
        )
        .debug_selector(move || format!("group-lead:{group}"))
    }
}
