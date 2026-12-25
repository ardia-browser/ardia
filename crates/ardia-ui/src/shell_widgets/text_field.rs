use ardia_shell::{NativeWidget, WidgetContext, WidgetEmitter};
use gpui::{AnyElement, App, Entity, SharedString, Subscription, Window, prelude::*};
use serde_json::json;

use super::{MAX_INPUT_BYTES, clip, color, styled};
use crate::primitives::text_input::{
    InputEvent, InputStyle, TextInput, focus_input, plugin_field_box,
};

#[derive(Default)]
pub(super) struct EchoGuard {
    sent: u64,
    answered: u64,
    last_value: Option<String>,
}

impl EchoGuard {
    pub(super) fn posted(&mut self, seq: u64) {
        self.sent = self.sent.max(seq);
    }

    pub(super) fn resolve(
        &mut self,
        value: Option<&str>,
        seen: u64,
        text: &str,
        focused: bool,
    ) -> Option<String> {
        let value = value?;
        if seen < self.sent {
            return None;
        }
        let answer = self.answered < self.sent;
        self.answered = self.sent;
        let changed = self.last_value.as_deref() != Some(value);
        self.last_value = Some(value.to_owned());
        (value != text && (answer || changed || !focused)).then(|| value.to_owned())
    }
}

struct ShellInput {
    input: Entity<TextInput>,
    placeholder: SharedString,
    echoes: EchoGuard,
    emitter: Option<WidgetEmitter>,
    focused_for: Option<f64>,
    _events: Subscription,
}

impl ShellInput {
    fn new(placeholder: SharedString, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder.clone(), cx);
            input.set_verbatim_placeholder(true);
            input
        });
        let events = cx.subscribe(
            &input,
            |shell: &mut ShellInput, input, event: &InputEvent, cx| {
                let name = match event {
                    InputEvent::Changed { .. } => "change",
                    InputEvent::Submit(_) => "submit",
                    InputEvent::Cancel => "cancel",
                    _ => return,
                };
                let text = clip(input.read(cx).text(), MAX_INPUT_BYTES);
                if let Some(seq) = shell
                    .emitter
                    .as_ref()
                    .and_then(|emitter| emitter.emit_seq(name, &json!(text)))
                {
                    shell.echoes.posted(seq);
                }
            },
        );
        ShellInput {
            input,
            placeholder,
            echoes: EchoGuard::default(),
            emitter: None,
            focused_for: None,
            _events: events,
        }
    }
}

pub(super) fn input_rows(rows: Option<f64>, most: Option<f64>) -> std::ops::RangeInclusive<u16> {
    let least = rows.map_or(1, |rows| rows.clamp(1.0, 40.0) as u16);
    let most = most.map_or(least.max(8), |most| most.clamp(1.0, 40.0) as u16);
    least..=most.max(least)
}

pub struct TextInputWidget;

impl NativeWidget for TextInputWidget {
    fn props_type(&self) -> &str {
        "{ value?: string; placeholder?: string; multiline?: boolean; rows?: number; maxRows?: number; secure?: boolean; autoFocus?: boolean; focusNonce?: number }"
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        &[
            ("change", "string"),
            ("submit", "string"),
            ("cancel", "string"),
        ]
    }

    fn doc(&self) -> Option<&str> {
        Some(
            "Ardia's native text field with IME, undo and selection. With multiline it wraps and grows from rows to maxRows, Return starts a new line and Command-Return (Control-Return elsewhere) submits. autoFocus takes the keyboard once, focusNonce each time it changes, and Escape reports cancel, or goes to the view's onKeyDown when nothing listens for it.",
        )
    }

    fn render(&self, cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
        let placeholder =
            SharedString::from(clip(cx.prop_str("placeholder").unwrap_or(""), 512).to_owned());
        let value = cx
            .prop_str("value")
            .map(|value| clip(value, MAX_INPUT_BYTES).to_owned());
        let state = {
            let placeholder = placeholder.clone();
            window.use_keyed_state(cx.id.clone(), app, move |_, cx| {
                ShellInput::new(placeholder, cx)
            })
        };
        let multiline = cx.prop_bool("multiline").unwrap_or(false);
        let secure = cx.prop_bool("secure").unwrap_or(false);
        let rows = multiline.then(|| input_rows(cx.prop_f64("rows"), cx.prop_f64("maxRows")));
        let wants_focus = cx
            .prop_f64("focusNonce")
            .or_else(|| cx.prop_bool("autoFocus")?.then_some(0.0));
        let emitter = cx.emitter.clone();
        let hears_cancel = emitter.listens("cancel");
        let seen = emitter.event_seq();
        let input = state.read(app).input.clone();
        let focused = input.read(app).is_focused(window);
        let current = input.read(app).text().to_owned();
        let (stale, apply, takes_focus) = state.update(app, |shell, _| {
            shell.emitter = Some(emitter);
            let takes_focus = wants_focus.is_some() && shell.focused_for != wants_focus;
            shell.focused_for = wants_focus;
            let stale = shell.placeholder != placeholder;
            shell.placeholder = placeholder.clone();
            let apply = shell
                .echoes
                .resolve(value.as_deref(), seen, &current, focused);
            (stale, apply, takes_focus)
        });
        input.update(app, |input, icx| {
            input.set_multiline(multiline, icx);
            input.set_growth(rows, icx);
            input.set_secure(secure, icx);
            input.set_passes_escape(!hears_cancel);
            if stale {
                input.set_placeholder(placeholder.clone(), icx);
            }
            input.set_style(
                InputStyle {
                    text: color(&cx, "foreground"),
                    placeholder: color(&cx, "muted"),
                    caret: color(&cx, "accent"),
                    selection: cx
                        .palette
                        .get("selection")
                        .unwrap_or_else(|| color(&cx, "surface-hover")),
                    ..InputStyle::default()
                },
                icx,
            );
            if let Some(value) = apply {
                input.set_text(value, false, icx);
            }
        });
        if takes_focus {
            let input = input.clone();
            window.defer(app, move |window, app| focus_input(&input, window, app));
        }
        styled(
            plugin_field_box(&input, multiline, color(&cx, "border"))
                .debug_selector(|| "shell-text-input".to_owned()),
            cx.style,
        )
        .child(input)
        .into_any_element()
    }
}
