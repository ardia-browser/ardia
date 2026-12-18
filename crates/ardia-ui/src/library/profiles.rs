use std::rc::Rc;

use ardia_state::{BrowserState, ProfileId};
use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};

use crate::library::format::tab_count;
use crate::library::items::ProfileItem;
use crate::library::model::{ItemKey, LibraryMsg, LibraryUi, Section};
use crate::library::panel::{Body, Opener, empty_state, empty_title, slot_key};
use crate::library::profile_edit;
use crate::msg::Msg;
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::IconButton;
use crate::primitives::icons::{Icon, symbol_icon};
use crate::primitives::tokens::type_size;
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const CARD: f32 = crate::library::layout::PROFILE_CARD;
pub const GAP: f32 = crate::library::layout::PROFILE_GAP;
pub const PAD: f32 = crate::library::layout::PROFILE_PAD;
pub const CARD_MIN_HEIGHT: f32 = 220.0;
pub const CARD_PAD: f32 = 12.0;
pub const CARD_PAD_BOTTOM: f32 = 8.0;
pub const CARD_GAP: f32 = 4.0;
pub const ROW_TOP: f32 = 6.0;
pub const HEADER_GAP: f32 = 8.0;
pub const BADGE: f32 = 28.0;
pub const SELECTED_BORDER: f32 = 2.0;
pub const HAIRLINE: f32 = 0.5;
pub const HANDLE_GLYPH: f32 = 11.0;
pub const HANDLE_BOX: f32 = 22.0;
pub const ADD: f32 = crate::library::layout::PROFILE_ADD;
pub const ADD_RING: f32 = 1.0;
pub const SMALL_BOX: f32 = 22.0;
pub const SMALL_RADIUS: f32 = 6.0;
pub const SMALL_GLYPH: f32 = 12.0;

pub fn profile_items(state: &BrowserState, current: Option<&ProfileId>) -> Vec<ProfileItem> {
    state
        .profile_order
        .iter()
        .filter(|id| !id.is_incognito())
        .filter_map(|id| state.profile(id.as_str()))
        .map(|profile| ProfileItem {
            id: profile.id.clone(),
            name: profile.name.clone(),
            tab_count: state
                .tabs
                .values()
                .filter(|tab| tab.profile_id == profile.id)
                .count(),
            current: current == Some(&profile.id),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardState {
    Rest,
    Hover,
    Pressed,
}

pub fn card_tint(accent: gpui::Hsla, dark: bool, state: CardState) -> gpui::Hsla {
    let share = match (dark, state) {
        (true, CardState::Rest) => 0.22,
        (true, CardState::Hover) => 0.3,
        (true, CardState::Pressed) => 0.38,
        (false, CardState::Rest) => 0.24,
        (false, CardState::Hover) => 0.32,
        (false, CardState::Pressed) => 0.4,
    };
    accent.opacity(share)
}

pub fn ring_of(current: bool, lit: bool) -> f32 {
    if current || lit {
        SELECTED_BORDER
    } else {
        HAIRLINE
    }
}

fn small_button(
    c: &Chrome,
    id: SharedString,
    icon: Icon,
    symbol: &'static str,
    tip: &'static str,
    open: crate::library::item_menu::Opener,
) -> AnyElement {
    let p = *c.p;
    IconButton::new(id, icon, &p)
        .symbol_name(symbol)
        .square(SMALL_BOX, SMALL_RADIUS)
        .glyph(SMALL_GLYPH)
        .color(p.text_secondary)
        .tooltip(tip, &p)
        .label(tip)
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let at = event.position();
            open(at, window, cx)
        })
        .into_any_element()
}

fn icon_button(
    c: &Chrome,
    id: &ProfileId,
    key: &str,
    profile: &ardia_state::profiles::Profile,
) -> AnyElement {
    let p = *c.p;
    let emit = c.emit.clone();
    let id = id.clone();
    div()
        .id(SharedString::from(format!("library-profile-icon:{key}")))
        .debug_selector(|| "library-profile-icon".into())
        .a11y_button("Change Icon")
        .rounded_full()
        .tooltip(crate::primitives::controls::tooltip(
            SharedString::new_static("Change Icon"),
            &p,
        ))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let at = event.position();
            let anchor = crate::icon_picker::Anchor {
                x: f32::from(at.x) - BADGE / 2.0,
                y: f32::from(at.y) - BADGE / 2.0,
                width: BADGE,
                height: BADGE,
            };
            emit.send(
                Msg::People(crate::profiles::layer::PeopleMsg::AnchorAt(Some(anchor))),
                window,
                cx,
            );
            emit.send(
                Msg::People(crate::profiles::layer::PeopleMsg::OpenIconPicker {
                    profile: id.clone(),
                    place: crate::profiles::layer::ProfilePlace::Sidebar,
                }),
                window,
                cx,
            );
        })
        .child(crate::profiles::profile_badge(
            c.host.as_ref(),
            profile,
            BADGE,
        ))
        .into_any_element()
}

fn card(c: &Chrome, item: &ProfileItem, lit: bool, now: std::time::Instant) -> AnyElement {
    let p = *c.p;
    let window_key = c.window.id.as_str().to_owned();
    let still = crate::sidebar::motion_clock::still();
    let renaming = profile_edit::renaming(&window_key).as_ref() == Some(&item.id);
    let lifted = profile_edit::lifted(&window_key).as_ref() == Some(&item.id);
    let offset = profile_edit::offset_of(&window_key, &item.id, now, still);
    let Some(profile) = c.state.profile(item.id.as_str()) else {
        return div().into_any_element();
    };
    let accent = crate::primitives::theme_bridge::hsla(ardia_theme::profile_accent(profile.look()));
    let dark = c.look.dark;
    let current = item.current;
    let ring = ring_of(item.current, lit);
    let count = tab_count(item.tab_count);
    let label = if item.current {
        format!("{}, {count}, current profile", item.name)
    } else {
        format!("{}, {count}", item.name)
    };
    let key = slot_key(&ItemKey::Profile(item.id.clone()));
    let menu = crate::library::item_menu::profile_menu(c, &item.id);
    let ring_color = if item.current {
        accent
    } else if lit {
        p.accent
    } else {
        p.pinned_resting_stroke
    };
    let (hover, pressed) = (
        card_tint(accent, dark, CardState::Hover),
        card_tint(accent, dark, CardState::Pressed),
    );
    div()
        .id(SharedString::from(format!("library-profile:{key}")))
        .debug_selector(|| "library-profile-card".into())
        .a11y_button(label)
        .a11y_toggled(item.current)
        .flex_none()
        .w(px(CARD))
        .min_h(px(CARD_MIN_HEIGHT))
        .p(px(CARD_PAD - ring))
        .pb(px(CARD_PAD_BOTTOM - ring))
        .rounded(px(crate::library::cards::radius()))
        .border(px(ring))
        .border_color(ring_color)
        .bg(card_tint(
            accent,
            dark,
            if lifted {
                CardState::Hover
            } else {
                CardState::Rest
            },
        ))
        .hover(move |style| style.bg(hover))
        .when(!renaming, |this| {
            this.active(move |style| style.bg(pressed))
        })
        .relative()
        .left(px(offset))
        .when(lifted, |this| {
            this.scale(profile_edit::LIFT_SCALE)
                .shadow(crate::primitives::controls::tooltip_card_shadows(dark).to_vec())
        })
        .flex()
        .flex_col()
        .gap(px(CARD_GAP))
        .on_mouse_down(gpui::MouseButton::Left, {
            let window_key = window_key.clone();
            let id = item.id.clone();
            let emit = c.emit.clone();
            move |event, window, cx| {
                profile_edit::press(&window_key, &id, f32::from(event.position.x));
                if profile_edit::renaming(&window_key).is_none() {
                    emit.send(
                        Msg::Library(LibraryMsg::Cursor(Some(ItemKey::Profile(id.clone())))),
                        window,
                        cx,
                    );
                    profile_edit::focus_list(&window_key, &emit, window, cx);
                }
            }
        })
        .on_click({
            let emit = c.emit.clone();
            let window_key = window_key.clone();
            let id = item.id.clone();
            move |_, window, cx| {
                if profile_edit::take_dragged(&window_key)
                    || profile_edit::renaming(&window_key).is_some()
                {
                    return;
                }
                emit.send(Msg::Library(LibraryMsg::Pick(id.clone())), window, cx);
            }
        })
        .map(|this| crate::library::item_menu::with_menu(this, menu.clone()))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(HEADER_GAP))
                .min_h(px(BADGE))
                .child(
                    div()
                        .flex_none()
                        .debug_selector(move || {
                            if current {
                                "library-profile-badge-current".into()
                            } else {
                                "library-profile-badge-other".into()
                            }
                        })
                        .child(icon_button(c, &item.id, &key, profile)),
                )
                .map(|this| {
                    if renaming {
                        this.child(profile_edit::RenameSlot {
                            host: std::sync::Arc::clone(c.host),
                            window_key: window_key.clone(),
                            id: item.id.clone(),
                            name: item.name.clone(),
                            p,
                            emit: c.emit.clone(),
                        })
                    } else {
                        this.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(type_size::body()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(SharedString::from(item.name.clone())),
                        )
                        .child(small_button(
                            c,
                            SharedString::from(format!("library-profile-color:{key}")),
                            Icon::Palette,
                            "paintpalette",
                            "Color",
                            menu.clone(),
                        ))
                    }
                }),
        )
        .child(
            div()
                .pl(px(BADGE + HEADER_GAP))
                .truncate()
                .text_size(px(type_size::caption()))
                .text_color(p.text_secondary)
                .child(SharedString::from(count)),
        )
        .child(
            div()
                .mt_auto()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .size(px(HANDLE_BOX))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(symbol_icon(
                            SharedString::new_static("arrow.left.arrow.right"),
                            Icon::SwapHorizontal,
                            HANDLE_GLYPH,
                            p.text_tertiary,
                        )),
                )
                .child(small_button(
                    c,
                    SharedString::from(format!("library-profile-more:{key}")),
                    Icon::Ellipsis,
                    "ellipsis",
                    "More",
                    menu,
                )),
        )
        .into_any_element()
}

fn add_card(c: &Chrome) -> AnyElement {
    let p = *c.p;
    div()
        .flex_none()
        .flex()
        .items_center()
        .self_stretch()
        .child(
            div()
                .size(px(ADD))
                .rounded_full()
                .border(px(ADD_RING))
                .border_color(p.pinned_resting_stroke)
                .bg(p.panel)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    IconButton::new("library-profile-add", Icon::Plus, &p)
                        .symbol_name("plus")
                        .square(ADD - 2.0 * ADD_RING, (ADD - 2.0 * ADD_RING) / 2.0)
                        .glyph(SMALL_GLYPH)
                        .color(p.text_secondary)
                        .tooltip("New Profile", &p)
                        .label("New Profile")
                        .on_click(c.emit.click(Msg::command("newProfile"))),
                ),
        )
        .into_any_element()
}

pub fn body(c: &Chrome, ui: &LibraryUi) -> Body {
    let current = crate::library::folder::owning_profile(c.state, c.window.id.as_str());
    let items = profile_items(c.state, current.as_ref());
    if items.is_empty() {
        return Body::still(empty_state(c, empty_title(Section::Profiles, false), None));
    }
    let keys: Rc<[ItemKey]> = items
        .iter()
        .map(|item| ItemKey::Profile(item.id.clone()))
        .collect();
    let opener: Opener = {
        let ids: Vec<ProfileId> = items.iter().map(|item| item.id.clone()).collect();
        let emit = c.emit.clone();
        Rc::new(move |at, window, cx| {
            if let Some(id) = ids.get(at) {
                emit.send(Msg::Library(LibraryMsg::Pick(id.clone())), window, cx);
            }
        })
    };
    let window_key = c.window.id.as_str().to_owned();
    let ids: Rc<[ProfileId]> = items.iter().map(|item| item.id.clone()).collect();
    let renamer: Opener = {
        let ids = Rc::clone(&ids);
        let window_key = window_key.clone();
        let redraw = crate::window::panes::redraw_here();
        Rc::new(move |at, window, cx| {
            if let Some(id) = ids.get(at) {
                profile_edit::start_rename(&window_key, id);
                redraw.run(window, cx);
            }
        })
    };
    let deleter: Opener = {
        let ids = Rc::clone(&ids);
        let host = std::sync::Arc::clone(c.host);
        Rc::new(move |at, window, cx| {
            let Some(id) = ids.get(at).cloned() else {
                return;
            };
            let Some(question) = profile_edit::delete_question(&host.store().snapshot(), &id)
            else {
                return;
            };
            let answer = host.confirm_attached(window, cx, question);
            let host = std::sync::Arc::clone(&host);
            cx.spawn(async move |_| {
                if answer.await.unwrap_or(false) {
                    host.dispatch(ardia_state::Action::DeleteProfile { profile: id });
                }
            })
            .detach();
        })
    };
    let now = crate::sidebar::motion_clock::now();
    let lifted = profile_edit::lifted(&window_key);
    let cursor = ui.cursor.clone();
    let cards: Vec<AnyElement> = items
        .iter()
        .map(|item| {
            let lit = cursor.as_ref() == Some(&ItemKey::Profile(item.id.clone()));
            let shown = card(c, item, lit, now);
            if lifted.as_ref() == Some(&item.id) {
                gpui::deferred(shown).with_priority(1).into_any_element()
            } else {
                shown
            }
        })
        .collect();
    let count = cards.len();
    let settling = profile_edit::settling(&window_key, now);
    let on_move = {
        let window_key = window_key.clone();
        let ids = Rc::clone(&ids);
        let redraw = crate::window::panes::redraw_here();
        move |event: &gpui::MouseMoveEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                return;
            }
            let now = crate::sidebar::motion_clock::now();
            let still = crate::sidebar::motion_clock::still();
            if profile_edit::drag_to(&window_key, &ids, f32::from(event.position.x), now, still) {
                redraw.run(window, cx);
            }
        }
    };
    let on_up = {
        let ids = Rc::clone(&ids);
        let emit = c.emit.clone();
        let host = std::sync::Arc::clone(c.host);
        let redraw = crate::window::panes::redraw_here();
        move |_: &gpui::MouseUpEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            let now = crate::sidebar::motion_clock::now();
            let still = crate::sidebar::motion_clock::still();
            if let Some((from, to)) = profile_edit::release(&window_key, true, now, still) {
                let state = host.store().snapshot();
                let order = profile_edit::reordered(&state, &ids, from, to);
                emit.send(
                    Msg::Store(ardia_state::Action::ReorderProfiles { order }),
                    window,
                    cx,
                );
            }
            redraw.run(window, cx);
        }
    };
    Body {
        element: div()
            .id("library-profiles")
            .size_full()
            .overflow_x_scroll()
            .child(
                div()
                    .min_h_full()
                    .p(px(PAD))
                    .pt(px(ROW_TOP))
                    .flex()
                    .flex_row()
                    .gap(px(GAP))
                    .children(cards)
                    .child(add_card(c)),
            )
            .on_mouse_move(on_move)
            .on_mouse_up(gpui::MouseButton::Left, on_up.clone())
            .on_mouse_up_out(gpui::MouseButton::Left, on_up)
            .when(settling, |this| {
                this.child(crate::library::panel::Effects::new(
                    c.emit,
                    Vec::new(),
                    true,
                ))
            })
            .into_any_element(),
        keys,
        columns: count.max(1),
        open: Some(opener),
        rename: Some(renamer),
        delete: Some(deleter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_regular_profile_gets_one_card_and_the_current_one_is_marked() {
        let store = ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("library-profiles"),
        );
        for name in ["Home", "Work"] {
            store
                .dispatch(ardia_state::Action::CreateProfile {
                    name: name.into(),
                    color: None,
                    icon: None,
                })
                .expect("a profile");
        }
        let state = store.snapshot();
        let work = state
            .profile_order
            .iter()
            .find(|id| state.profile(id.as_str()).is_some_and(|p| p.name == "Work"))
            .cloned()
            .expect("work");
        let items = profile_items(&state, Some(&work));
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert!(names.contains(&"Home") && names.contains(&"Work"));
        assert_eq!(items.iter().filter(|item| item.current).count(), 1);
        assert!(items.iter().any(|item| item.current && item.name == "Work"));
    }

    #[test]
    fn cards_tint_with_the_profile_accent_and_ring_the_current_one() {
        let accent = gpui::hsla(0.6, 0.7, 0.5, 1.0);
        assert_eq!(card_tint(accent, true, CardState::Rest).a, 0.22);
        assert_eq!(card_tint(accent, true, CardState::Hover).a, 0.3);
        assert_eq!(card_tint(accent, true, CardState::Pressed).a, 0.38);
        assert_eq!(card_tint(accent, false, CardState::Rest).a, 0.24);
        assert_eq!(card_tint(accent, false, CardState::Pressed).a, 0.4);
        assert_eq!(ring_of(true, false), SELECTED_BORDER);
        assert_eq!(ring_of(false, true), SELECTED_BORDER);
        assert_eq!(ring_of(false, false), HAIRLINE);
        assert_eq!((BADGE, CARD, CARD_MIN_HEIGHT), (28.0, 180.0, 220.0));
    }
}
