use super::*;

#[derive(IntoElement)]
pub(crate) struct ToolbarButton {
    root: Stateful<Div>,
    corner: f32,
    enabled: bool,
    open: bool,
    hover: Hsla,
    pressed: Hsla,
    ring: Hsla,
}

impl ToolbarButton {
    pub(crate) fn target(
        base: Div,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        base.id(id).a11y_button(label)
    }

    pub(crate) fn new(root: Stateful<Div>, side: f32, corner: f32, p: &Palette) -> Self {
        Self {
            root: root
                .flex_none()
                .size(px(side))
                .rounded(px(corner))
                .flex()
                .items_center()
                .justify_center(),
            corner,
            enabled: true,
            open: false,
            hover: p.toolbar_hover,
            pressed: p.toolbar_pressed,
            ring: p.form_accent,
        }
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(crate) fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

impl RenderOnce for ToolbarButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = self.enabled;
        let open = self.open && enabled;
        let Pressable {
            element,
            shown,
            focused,
        } = interactive(
            self.root,
            None,
            enabled,
            window,
            cx,
            |hovered, pressed| enabled && (hovered || pressed || open),
            open,
        );
        let fill = if shown.pressed || open {
            self.pressed
        } else {
            self.hover
        };
        element
            .aria_disabled(!enabled)
            .when(shown.fill > 0., |this| this.bg(fill.opacity(shown.fill)))
            .when(focused, |this| {
                this.child(focus_ring(self.ring, self.corner, false))
            })
    }
}

impl IconButton {
    pub fn toolbar_surface(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        side: f32,
        corner: f32,
        open: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        Self::toolbar_surface_on(
            div(),
            id,
            label,
            side,
            corner,
            open,
            (p.toolbar_hover, p.toolbar_pressed),
        )
    }

    pub(crate) fn toolbar_surface_on(
        base: Div,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        side: f32,
        corner: f32,
        open: bool,
        (hover, pressed): (Hsla, Hsla),
    ) -> Stateful<Div> {
        base.id(id)
            .a11y_button(label)
            .flex_none()
            .relative()
            .size(px(side))
            .rounded(px(corner))
            .flex()
            .items_center()
            .justify_center()
            .when(open, |this| this.bg(pressed))
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(pressed))
    }

    pub(crate) fn toolbar_chip_on(
        base: Div,
        id: impl Into<ElementId>,
        height: f32,
        titled: bool,
        open: bool,
        fills: (Hsla, Hsla),
    ) -> Stateful<Div> {
        Self::toolbar_surface_on(base, id, "", height, radius::toolbar(), open, fills)
            .w_auto()
            .min_w(px(height))
            .gap(px(TOOLBAR_CHIP_GAP))
            .when(titled, |this| this.px(px(TOOLBAR_CHIP_PADDING)))
    }

    pub(crate) fn toolbar_chip_drop_target(
        chip: Stateful<Div>,
        dropping: bool,
        (fill, ring): (Hsla, Hsla),
    ) -> Stateful<Div> {
        chip.when(dropping, |this| {
            this.bg(fill)
                .border(px(TOOLBAR_DROP_RING))
                .border_color(ring)
        })
    }
}
