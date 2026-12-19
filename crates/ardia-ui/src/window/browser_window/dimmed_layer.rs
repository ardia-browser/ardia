use super::*;

impl BrowserWindowView {
    pub(super) fn dimmed_controls(
        &self,
        layout: &ChromeLayout,
        window: &Window,
    ) -> Option<crate::window::dimmed_controls::DimmedControls> {
        crate::window::dimmed_controls::dimmed_controls(crate::window::dimmed_controls::DimInput {
            platform: ardia_state::shortcuts::Platform::current(),
            full_screen: window.is_fullscreen(),
            lights: layout.lights,
            dark: self.look.dark,
        })
    }

    pub(super) fn dimmed_controls_layer(
        &self,
        layout: &ChromeLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(dimmed) = self.dimmed_controls(layout, window) else {
            return Vec::new();
        };
        let region = crate::window::dimmed_controls::hover_rect(dimmed.first);
        let hover = div()
            .id("window-controls-hover")
            .debug_selector(|| "window-controls-hover".into())
            .absolute()
            .left(crate::scale::px(region.x))
            .top(crate::scale::px(region.y))
            .w(crate::scale::px(region.w))
            .h(crate::scale::px(region.h))
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| {
                if view.controls_hovered != *hovered {
                    view.controls_hovered = *hovered;
                    cx.notify();
                }
            }))
            .into_any_element();
        let mut layer = if self.controls_hovered {
            Vec::new()
        } else {
            crate::window::dimmed_controls::discs(dimmed)
        };
        layer.push(hover);
        layer
    }
}
