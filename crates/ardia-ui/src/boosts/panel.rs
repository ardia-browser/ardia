use std::sync::Arc;

use ardia_state::boosts::{Boost, BoostPatch};
use ardia_state::tabs::Tab;
use ardia_state::{Action, ProfileId, TabId, WindowId};
use gpui::{
    AnyElement, Context, ElementId, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window, div, prelude::*,
};

use crate::boosts::editor::BoostEditorView;
use crate::boosts::tokens;
use crate::boosts::{boost_host, describe::plural};
use crate::host::UiHost;
use crate::look::{Look, Palette};
use crate::primitives::appear::OriginX;
use crate::primitives::controls::{ButtonKind, IconButton, PushButton, Toggle, glass_panel};
use crate::primitives::icons::Icon;
use crate::primitives::tokens::{space, type_size};
use crate::scale::px;
use crate::site::controls::PanelPlace;
use crate::site::parts::appear_from;

const ROW_HEIGHT: f32 = 34.0;

enum Mode {
    List,
    Editor(Entity<BoostEditorView>),
}

pub struct BoostsPanel {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    mode: Mode,
    tab: Option<TabId>,
    _subscription: Option<Subscription>,
}

pub fn placed(panel: &Entity<BoostsPanel>, place: &PanelPlace) -> AnyElement {
    let origin = if place.from_right {
        OriginX::Right
    } else {
        OriginX::Left
    };
    div()
        .absolute()
        .left(px(place.left))
        .top(px(place.top))
        .child(appear_from("site-boosts-in", panel.clone(), origin, false))
        .into_any_element()
}

impl BoostsPanel {
    pub fn new(host: Arc<dyn UiHost>, window_id: WindowId) -> Self {
        BoostsPanel {
            host,
            window_id,
            mode: Mode::List,
            tab: None,
            _subscription: None,
        }
    }

    pub fn editing(&self) -> Option<&Entity<BoostEditorView>> {
        match &self.mode {
            Mode::Editor(view) => Some(view),
            Mode::List => None,
        }
    }

    pub fn follow(&mut self, open: bool, active: Option<&TabId>, cx: &mut Context<Self>) -> bool {
        if !open {
            self.tab = None;
            if self.editing().is_some() {
                self.back(cx);
            }
            return false;
        }
        match (&self.tab, active) {
            (None, Some(active)) => {
                self.tab = Some(active.clone());
                false
            }
            (Some(shown), Some(active)) => shown != active,
            (_, None) => true,
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if let Mode::Editor(view) = std::mem::replace(&mut self.mode, Mode::List) {
            view.update(cx, |view, cx| view.finish(cx));
        }
        cx.notify();
    }

    fn active(&self) -> Option<Arc<Tab>> {
        self.host
            .store()
            .snapshot()
            .active_tab(self.window_id.as_str())
            .cloned()
    }

    fn close_popover(&self) {
        self.host.dispatch(Action::SetPopover {
            window: self.window_id.clone(),
            popover: None,
        });
    }

    fn edit(&mut self, profile: ProfileId, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.back(cx);
        let tab = self.tab.clone();
        let view = cx.new(|cx| {
            BoostEditorView::new(
                Arc::clone(&self.host),
                self.window_id.clone(),
                profile,
                id,
                tab,
                window,
                cx,
            )
        });
        let subscription = cx.subscribe(&view, |this, _, _, cx| {
            this.mode = Mode::List;
            cx.notify();
        });
        self.mode = Mode::Editor(view);
        self._subscription = Some(subscription);
        cx.notify();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active() else { return };
        let Some(host) = boost_host(&tab) else { return };
        let boost = Boost::create(&host, 0.0);
        let id = boost.id.clone();
        self.host.dispatch(Action::AddBoost {
            profile: tab.profile_id.clone(),
            boost: Box::new(boost),
        });
        self.edit(tab.profile_id.clone(), id, window, cx);
    }

    fn row(&self, boost: &Boost, profile: &ProfileId, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = boost.id.clone();
        let selector = format!("boost-row:{id}");
        let toggle_host = Arc::clone(&self.host);
        let toggle_profile = profile.clone();
        let toggle_id = id.clone();
        let edit_profile = profile.clone();
        let edit_id = id.clone();
        let button_profile = profile.clone();
        let button_id = id.clone();
        div()
            .id(ElementId::Name(format!("boost-row-{id}").into()))
            .debug_selector(move || selector)
            .h(px(ROW_HEIGHT))
            .mx(px(space::S))
            .px(px(space::M))
            .flex()
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(space::M))
            .rounded(px(ardia_theme::tokens::radius::control()))
            .cursor_pointer()
            .hover(|style| style.bg(p.control_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.edit(edit_profile.clone(), edit_id.clone(), window, cx)
            }))
            .child(crate::icon_picker::symbols::symbol(
                self.host.as_ref(),
                "paintbrush.fill",
                12.0,
                18.0,
                crate::icon_picker::symbols::SymbolWeight::Regular,
                p.icon,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(boost.name.clone()),
            )
            .when(!boost.enabled, |this| {
                this.child(
                    div()
                        .text_size(px(type_size::small()))
                        .text_color(p.text_secondary)
                        .child("Off"),
                )
            })
            .child(
                IconButton::new(
                    ElementId::Name(format!("boost-edit-{id}").into()),
                    Icon::Ellipsis,
                    p,
                )
                .square(22., 5.)
                .glyph(12.)
                .tooltip("Edit Boost", p)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.edit(button_profile.clone(), button_id.clone(), window, cx)
                })),
            )
            .child(
                div()
                    .debug_selector({
                        let id = id.clone();
                        move || format!("boost-toggle:{id}")
                    })
                    .child(
                        Toggle::new(
                            ElementId::Name(format!("boost-toggle-{id}").into()),
                            boost.enabled,
                            p,
                        )
                        .panel()
                        .label(format!("{} enabled", boost.name))
                        .on_toggle(move |on, _, _| {
                            toggle_host.dispatch(Action::UpdateBoost {
                                profile: toggle_profile.clone(),
                                id: toggle_id.clone(),
                                patch: Box::new(BoostPatch::enabled(on)),
                            })
                        }),
                    ),
            )
            .into_any_element()
    }

    fn list(&self, tab: &Tab, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let p = look.p;
        let state = self.host.store().snapshot();
        let host = boost_host(tab);
        let boosts: Vec<Boost> = host
            .as_deref()
            .map(|host| {
                state
                    .boosts_of(&tab.profile_id)
                    .iter()
                    .filter(|boost| boost.matches_host(host))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let subtitle = match &host {
            Some(host) => host.clone(),
            None => "Boosts can't change this page".to_owned(),
        };
        let summary = if host.is_some() {
            plural(boosts.len(), "Boost")
        } else {
            String::new()
        };
        let header = div()
            .h(px(tokens::HEADER_HEIGHT))
            .px(px(tokens::PAD))
            .flex()
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(space::M))
            .child(crate::icon_picker::symbols::symbol(
                self.host.as_ref(),
                "paintbrush.fill",
                13.0,
                18.0,
                crate::icon_picker::symbols::SymbolWeight::Regular,
                p.icon,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Boosts"))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(type_size::small()))
                            .text_color(p.text_secondary)
                            .child(SharedString::from(subtitle)),
                    ),
            )
            .child(
                div()
                    .text_size(px(type_size::small()))
                    .text_color(p.text_secondary)
                    .child(SharedString::from(summary)),
            );
        let can_create = host.is_some();
        let profile = tab.profile_id.clone();
        let rows: Vec<AnyElement> = boosts
            .iter()
            .map(|boost| self.row(boost, &profile, &p, cx))
            .collect();
        let divider = || div().h(px(0.5)).w_full().flex_none().bg(p.divider);
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(divider())
            .child(
                div()
                    .id("boost-list")
                    .max_h(px(tokens::SCROLL_MAX))
                    .overflow_y_scroll()
                    .py(px(space::S))
                    .flex()
                    .flex_col()
                    .when(rows.is_empty() && can_create, |this| {
                        this.child(
                            div()
                                .px(px(tokens::PAD))
                                .py(px(space::M))
                                .text_size(px(type_size::small()))
                                .text_color(p.text_secondary)
                                .child("No Boosts for this site yet."),
                        )
                    })
                    .children(rows),
            )
            .child(divider())
            .child(
                div()
                    .p(px(tokens::PAD))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(space::M))
                    .child(
                        div()
                            .debug_selector(|| "boost-done".into())
                            .child(
                                PushButton::new("boost-done", "Done", &p)
                                    .on_click(cx.listener(|this, _, _, _| this.close_popover())),
                            ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "boost-new".into())
                            .child(
                                PushButton::new("boost-new-button", "New Boost", &p)
                                    .kind(ButtonKind::Primary)
                                    .disabled(!can_create)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create(window, cx)
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for BoostsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.host.store().snapshot();
        let look = Look::new(&state, self.window_id.as_str(), window.appearance());
        let p = look.p;
        let content = match (&self.mode, self.active()) {
            (Mode::Editor(view), _) => view.clone().into_any_element(),
            (Mode::List, Some(tab)) => self.list(&tab, &look, cx),
            (Mode::List, None) => div().into_any_element(),
        };
        glass_panel(
            "site-boosts",
            look.glass,
            ardia_theme::layout::panel::RADIUS,
            &p,
        )
        .debug_selector(|| "site-boosts".into())
        .w(px(tokens::WIDTH))
        .text_color(p.text)
        .text_size(px(type_size::body()))
        .child(content)
    }
}
