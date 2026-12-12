use std::sync::Arc;

use ardia_state::boosts::Boost;
use ardia_state::{Action, ProfileId, WindowId};
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window, deferred,
    div, prelude::*,
};

use crate::boosts::bind;
use crate::boosts::editor::{BoostEditorView, EditorEvent};
use crate::boosts::import::{ImportEvent, ImportView};
use crate::host::UiHost;
use crate::look::Look;
use crate::primitives::sheets::Dialog;
use crate::primitives::tokens::SheetSize;

const EDITOR_SHEET_PAD: f32 = 8.0;

enum Open {
    Editor(Entity<BoostEditorView>),
    Import(Entity<ImportView>),
}

pub struct BoostsLayer {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    open: Option<Open>,
    _subscription: Option<Subscription>,
}

impl BoostsLayer {
    pub fn new(host: Arc<dyn UiHost>, window_id: WindowId) -> Self {
        BoostsLayer {
            host,
            window_id,
            open: None,
            _subscription: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn editing(&self) -> Option<&Entity<BoostEditorView>> {
        match &self.open {
            Some(Open::Editor(view)) => Some(view),
            _ => None,
        }
    }

    pub fn importing(&self) -> Option<&Entity<ImportView>> {
        match &self.open {
            Some(Open::Import(view)) => Some(view),
            _ => None,
        }
    }

    pub fn edit(
        &mut self,
        profile: ProfileId,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        let view = cx.new(|cx| {
            BoostEditorView::new(
                Arc::clone(&self.host),
                self.window_id.clone(),
                profile,
                id,
                None,
                window,
                cx,
            )
        });
        let subscription = cx.subscribe(&view, |this, _, _: &EditorEvent, cx| {
            this.open = None;
            cx.notify();
        });
        self.open = Some(Open::Editor(view));
        self._subscription = Some(subscription);
        cx.notify();
    }

    pub fn create(&mut self, profile: ProfileId, window: &mut Window, cx: &mut Context<Self>) {
        let boost = Boost::create(ardia_state::boosts::EVERY_SITE, 0.0);
        let id = boost.id.clone();
        self.host.dispatch(Action::AddBoost {
            profile: profile.clone(),
            boost: Box::new(boost),
        });
        self.edit(profile, id, window, cx);
    }

    pub fn import(
        &mut self,
        profile: ProfileId,
        code: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        let view = cx.new(|cx| {
            ImportView::new(
                Arc::clone(&self.host),
                self.window_id.clone(),
                profile,
                code,
                window,
                cx,
            )
        });
        let subscription = cx.subscribe(&view, |this, _, _: &ImportEvent, cx| {
            this.open = None;
            cx.notify();
        });
        self.open = Some(Open::Import(view));
        self._subscription = Some(subscription);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(Open::Editor(view)) = self.open.take() {
            view.update(cx, |view, cx| view.finish(cx));
        }
        cx.notify();
    }

    fn look(&self, window: &Window) -> Look {
        let state = self.host.store().snapshot();
        Look::new(&state, self.window_id.as_str(), window.appearance())
    }
}

impl Render for BoostsLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else {
            return div().into_any_element();
        };
        let p = self.look(window).p;
        let dismiss = bind(cx, |this: &mut Self, (): (), _, cx| this.close(cx));
        let sheet = match open {
            Open::Editor(view) => Dialog::sheet("boost-editor-sheet", SheetSize::Xs, &p)
                .pad(EDITOR_SHEET_PAD)
                .on_dismiss(move |window, cx| dismiss((), window, cx))
                .child(view.clone()),
            Open::Import(view) => Dialog::sheet("boost-import-sheet", SheetSize::S, &p)
                .on_dismiss(move |window, cx| dismiss((), window, cx))
                .child(view.clone()),
        };
        deferred(
            div()
                .id("boosts-layer")
                .absolute()
                .inset_0()
                .child(sheet),
        )
        .with_priority(3)
        .into_any_element()
    }
}
