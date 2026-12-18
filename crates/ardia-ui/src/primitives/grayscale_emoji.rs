use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

pub struct GrayscaleEmoji {
    on: bool,
    child: AnyElement,
}

pub fn grayscale_emoji(on: bool, child: impl IntoElement) -> GrayscaleEmoji {
    GrayscaleEmoji {
        on,
        child: child.into_any_element(),
    }
}

impl Element for GrayscaleEmoji {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let on = self.on || window.grayscale_emoji();
        window.with_grayscale_emoji(on, |window| self.child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Context, ParentElement as _, Render, Styled as _, TestAppContext, canvas, div, px};

    use super::*;

    struct Probe {
        seen: Rc<RefCell<Vec<(&'static str, bool)>>>,
    }

    fn probe(name: &'static str, seen: &Rc<RefCell<Vec<(&'static str, bool)>>>) -> AnyElement {
        let seen = seen.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| seen.borrow_mut().push((name, window.grayscale_emoji())),
        )
        .size(px(10.0))
        .into_any_element()
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(probe("plain", &self.seen))
                .child(grayscale_emoji(true, probe("grey", &self.seen)))
                .child(grayscale_emoji(false, probe("off", &self.seen)))
                .child(probe("after", &self.seen))
        }
    }

    #[gpui::test]
    fn only_what_is_wrapped_paints_emoji_in_grayscale(cx: &mut TestAppContext) {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let window = cx.add_window({
            let seen = seen.clone();
            move |_, _| Probe { seen }
        });
        window
            .update(cx, |_, window, _| window.refresh())
            .expect("the window is open");
        cx.run_until_parked();
        let painted = seen.borrow().clone();
        for (name, grey) in [
            ("plain", false),
            ("grey", true),
            ("off", false),
            ("after", false),
        ] {
            assert!(
                painted.contains(&(name, grey)),
                "{name} should paint with grayscale {grey}: {painted:?}"
            );
        }
    }
}
