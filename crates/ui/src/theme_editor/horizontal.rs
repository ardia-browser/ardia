use super::*;

const COMPACT_SIDE: f32 = 206.0;
const RIGHT_COLUMN: f32 = 256.0;

pub(super) fn reader(editor: &ThemeEditor) -> impl Fn() -> ProfileTheme + 'static {
    let host = editor.host.clone();
    let subject = editor.subject.clone();
    let shown = editor.shown.clone();
    let fallback = editor.theme.clone();
    move || {
        let state = host.store().snapshot();
        if let Some(rest) = subject.as_ref().strip_prefix("boost:") {
            if let Some((profile, origin)) = rest.split_once('\n') {
                return state
                    .boosts
                    .get(profile, origin)
                    .and_then(|b| b.theme.clone())
                    .unwrap_or_else(|| fallback.clone());
            }
            return fallback.clone();
        }
        let Some(profile) = state.profile(subject.as_ref()) else {
            return fallback.clone();
        };
        match profile.theme.as_deref() {
            Some(theme) if theme.dark.is_some() && fallback.dark.is_none() => {
                theme.resolved(shown(theme).requested_dark)
            }
            Some(theme) => theme.clone(),
            None => preset_starting_theme(profile.color.preset().spec().swatch),
        }
    }
}

impl ThemeEditor {
    pub(crate) fn render_horizontal(self, modes: Option<AnyElement>) -> AnyElement {
        EditorView {
            editor: self,
            modes,
            details: None,
            horizontal: true,
        }
        .into_any_element()
    }

    pub(super) fn horizontal_content(
        &self,
        gesture: &Gesture,
        options: gpui::Entity<Options>,
        dots: motion::Dots,
        modes: Option<AnyElement>,
    ) -> AnyElement {
        let left = div()
            .relative()
            .flex_none()
            .size(px(COMPACT_SIDE))
            .child(self.pad(gesture, &options, dots, COMPACT_SIDE))
            .when_some(modes, |this, modes| {
                this.child(
                    div()
                        .absolute()
                        .top(px(space::S))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(modes),
                )
            })
            .child(
                div()
                    .absolute()
                    .bottom(px(space::S))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(self.stop_row(gesture)),
            );

        let right = div()
            .w(px(RIGHT_COLUMN))
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(self.swatches())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::L))
                    .child(div().flex_1().min_w_0().child(self.wave(gesture)))
                    .child(self.grain(gesture)),
            )
            .child(self.lightness(gesture))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::M))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.hex_entry(gesture, gpui::relative(1.0).into())),
                    )
                    .when(self.theme.look.stops.len() > 1, |this| {
                        let options = options.clone();
                        this.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::S))
                                .child(label("Linked", &self.p))
                                .child(
                                    Toggle::new(
                                        SharedString::from(format!("{}-link", self.id)),
                                        !gesture.independent,
                                        &self.p,
                                    )
                                    .label("Link colors")
                                    .native(self.native_form)
                                    .on_toggle(
                                        move |linked, window, cx| {
                                            options.update(cx, |o, _| o.independent = !linked);
                                            window.refresh();
                                        },
                                    ),
                                ),
                        )
                    }),
            );

        let gesture = gesture.clone();
        div()
            .id(self.id.clone())
            .relative()
            .child(gesture.capture())
            .capture_action({
                let gesture = gesture.clone();
                move |_: &crate::keybindings::Dismiss, window, cx| gesture.cancel(window, cx)
            })
            .capture_key_down(move |e, window, cx| {
                if e.keystroke.key == "escape" {
                    gesture.cancel(window, cx);
                }
            })
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::L))
            .text_color(self.p.text)
            .font_weight(FontWeight::NORMAL)
            .child(left)
            .child(right)
            .into_any_element()
    }
}
