use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, FontWeight, IntoElement, MouseButton, ParentElement, Styled, div, prelude::*,
};

use crate::icon_picker::symbols::SymbolWeight;
use crate::library::glyph::{self, Shown};
use crate::library::keys::{Step, list_step, opens_item, plain_key, rail_step};
use crate::library::model::{ExitCause, LibraryFocus, LibraryMsg, Section};
use crate::library::motion;
use crate::library::panel::{Effects, KeyScope, Scope};
use crate::library::{RAIL_WIDTH, sections_for};
use crate::msg::Msg;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::IconButton;
use crate::primitives::icons::Icon;
use crate::primitives::tokens::type_size;
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;
use crate::window::layout::WINDOW_CORNER_RADIUS;

pub const INSET: f32 = crate::library::layout::RAIL_INSET;
pub const ITEM: f32 = 68.0;
pub const GAP: f32 = 18.0;
pub const GLYPH: f32 = 19.0;
pub const GLYPH_BOX: f32 = 24.0;
pub const LABEL_GAP: f32 = 4.0;
pub const BACK_INSET: f32 = INSET;
pub const ITEM_RADIUS: f32 = 10.0;

pub fn item_radius() -> f32 {
    crate::library::search::radius()
}

pub fn back_radius() -> f32 {
    (WINDOW_CORNER_RADIUS - BACK_INSET).max(0.0)
}

pub fn fallback(section: Section) -> Icon {
    glyph::section(section).fallback
}

pub fn stack_height(count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    count as f32 * ITEM + (count - 1) as f32 * GAP
}

pub fn step_section(sections: &[Section], shown: Section, step: Step) -> Section {
    let at = sections.iter().position(|s| *s == shown).unwrap_or(0);
    let next = rail_step(at, sections.len(), step);
    sections.get(next).copied().unwrap_or(shown)
}

pub fn bounce_part(section: Section) -> &'static str {
    match section {
        Section::Media => "rail:media",
        Section::Downloads => "rail:downloads",
        Section::Profiles => "rail:profiles",
        Section::History => "rail:history",
    }
}

fn bounce_unless_pressed(window: &str, section: Section, now: Instant) {
    let part = bounce_part(section);
    let length = glyph::bounce_length(glyph::section(section));
    if motion::kick_at(window, part, now, length).is_none() {
        motion::start_bounce(window, part, now, false);
    }
}

pub fn weight_at(lit: f32) -> SymbolWeight {
    if lit >= 0.5 {
        SymbolWeight::Semibold
    } else {
        SymbolWeight::Regular
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub shown: Section,
    pub left: Option<Section>,
    pub at: Option<Instant>,
}

thread_local! {
    static CHOICES: RefCell<HashMap<String, Choice>> = RefCell::new(HashMap::new());
}

pub fn choice(window: &str, shown: Section, now: Instant, still: bool) -> Choice {
    CHOICES.with(|cell| {
        let mut choices = cell.borrow_mut();
        match choices.get_mut(window) {
            Some(choice) if choice.shown == shown => *choice,
            Some(choice) => {
                *choice = Choice {
                    shown,
                    left: Some(choice.shown),
                    at: (!still).then_some(now),
                };
                *choice
            }
            None => {
                let choice = Choice {
                    shown,
                    left: None,
                    at: None,
                };
                choices.insert(window.to_owned(), choice);
                choice
            }
        }
    })
}

pub fn fill_of(choice: &Choice, section: Section, now: Instant) -> f32 {
    let grown = motion::content_in(choice.at, now);
    if section == choice.shown {
        grown
    } else if choice.left == Some(section) {
        1.0 - grown
    } else {
        0.0
    }
}

pub fn forget_window(window: &str) {
    CHOICES.with(|cell| cell.borrow_mut().remove(window));
}

fn item(c: &Chrome, section: Section, selected: bool, fill: f32, now: Instant) -> AnyElement {
    let p = *c.p;
    let emit = c.emit.clone();
    let window = c.window.id.as_str();
    let mark = glyph::section(section);
    let kick = motion::kick_at(
        window,
        bounce_part(section),
        now,
        glyph::bounce_length(mark),
    );
    let pressed_window = window.to_owned();
    let redraw = crate::window::panes::redraw_here();
    let lit = fill.clamp(0.0, 1.0);
    let ink = crate::content::toolbar::mix(p.icon, p.text, lit);
    let label = crate::content::toolbar::mix(p.text_secondary, p.text, lit);
    div()
        .id(("library-rail-item", section.order()))
        .debug_selector(move || format!("library-rail-{}", section.title().to_lowercase()))
        .a11y(Role::Tab, section.title())
        .aria_selected(selected)
        .relative()
        .w(px(RAIL_WIDTH - 2.0 * INSET))
        .h(px(ITEM))
        .rounded(px(item_radius()))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(LABEL_GAP))
        .when(!selected, |this| {
            this.hover(move |style| style.bg(p.tab_hover))
        })
        .when(fill > 0.0, |this| {
            this.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(item_radius()))
                    .bg(p.tab_selected)
                    .opacity(fill),
            )
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            motion::start_bounce(
                &pressed_window,
                bounce_part(section),
                motion_clock::now(),
                motion_clock::still(),
            );
            if selected {
                redraw.run(window, cx);
            } else {
                emit.send(Msg::Library(LibraryMsg::Section(section)), window, cx);
            }
        })
        .child(
            div()
                .relative()
                .size(px(GLYPH_BOX))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph::glyph(
                    GLYPH_BOX,
                    Shown::new(mark, GLYPH, ink)
                        .weight(weight_at(lit))
                        .kick(kick),
                )),
        )
        .child(
            div()
                .debug_selector(move || {
                    format!("library-rail-label-{}", section.title().to_lowercase())
                })
                .relative()
                .text_size(px(type_size::caption()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(label)
                .child(section.title()),
        )
        .when(kick.is_some(), |this| {
            this.child(Effects::new(c.emit, Vec::new(), true))
        })
        .into_any_element()
}

fn back(c: &Chrome) -> AnyElement {
    let size = ardia_theme::tokens::icon_button::TOOLBAR;
    IconButton::new("library-back", Icon::ChevronLeft, c.p)
        .size(size)
        .square(size.box_size, back_radius())
        .tooltip("Back", c.p)
        .label("Back")
        .on_click(
            c.emit
                .click(Msg::Library(LibraryMsg::Close(ExitCause::Back))),
        )
        .into_any_element()
}

pub fn rail(c: &Chrome, shown: Section, private: bool) -> AnyElement {
    let sections = sections_for(private);
    let window = c.window.id.as_str();
    let now = motion_clock::now();
    let chosen = choice(window, shown, now, motion_clock::still());
    if chosen.at == Some(now) {
        bounce_unless_pressed(window, shown, now);
    }
    let fading = chosen
        .at
        .is_some_and(|_| motion::content_in(chosen.at, now) < 1.0);
    let emit = c.emit.clone();
    let on_key = Rc::new(
        move |event: &gpui::KeyDownEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
            let keystroke = &event.keystroke;
            if plain_key(keystroke) == Some("escape") {
                emit.send(
                    Msg::Library(LibraryMsg::Close(ExitCause::Escape)),
                    window,
                    cx,
                );
                return true;
            }
            if opens_item(keystroke) {
                emit.send(
                    Msg::Library(LibraryMsg::Focus(LibraryFocus::Rail)),
                    window,
                    cx,
                );
                return true;
            }
            match list_step(keystroke) {
                Some(step @ (Step::Up | Step::Down)) => {
                    let next = step_section(sections, shown, step);
                    if next != shown {
                        emit.send(Msg::Library(LibraryMsg::Section(next)), window, cx);
                    }
                    emit.send(
                        Msg::Library(LibraryMsg::Focus(LibraryFocus::Rail)),
                        window,
                        cx,
                    );
                    true
                }
                _ => false,
            }
        },
    );
    let column = div()
        .id("library-rail-stack")
        .size_full()
        .relative()
        .child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(GAP))
                .children(sections.iter().map(|section| {
                    item(
                        c,
                        *section,
                        *section == shown,
                        fill_of(&chosen, *section, now),
                        now,
                    )
                })),
        )
        .when(fading, |this| {
            this.child(Effects::new(c.emit, Vec::new(), true))
        })
        .child(
            div()
                .absolute()
                .bottom(px(BACK_INSET))
                .when(c.layout.trailing, |this| this.right(px(BACK_INSET)))
                .when(!c.layout.trailing, |this| this.left(px(BACK_INSET)))
                .child(back(c)),
        )
        .into_any_element();
    KeyScope::new(window, Scope::Rail, "Library Sections", column, on_key).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_section_reached_without_a_click_still_bounces_once() {
        let window = "rail-keys";
        let start = Instant::now();
        let first = choice(window, Section::Media, start, false);
        assert_eq!(first.at, None);
        let later = start + Duration::from_millis(30);
        let moved = choice(window, Section::History, later, false);
        assert_eq!(moved.at, Some(later));
        bounce_unless_pressed(window, Section::History, later);
        let length = glyph::bounce_length(glyph::HISTORY);
        let kick = motion::kick_at(window, bounce_part(Section::History), later, length);
        assert!(kick.is_some());
        let pressed_at = start + Duration::from_millis(10);
        motion::start_bounce(window, bounce_part(Section::Media), pressed_at, false);
        let length = glyph::bounce_length(glyph::MEDIA);
        let pressed = motion::kick_at(window, bounce_part(Section::Media), later, length)
            .map(|kick| kick.scale(0));
        bounce_unless_pressed(window, Section::Media, later);
        let after = motion::kick_at(window, bounce_part(Section::Media), later, length)
            .map(|kick| kick.scale(0));
        assert!(pressed.is_some());
        assert_eq!(after, pressed);
    }

    #[test]
    fn a_new_choice_fades_its_fill_in_while_the_old_one_fades_out() {
        let start = Instant::now();
        let first = choice("rail-fade", Section::Media, start, false);
        assert_eq!(fill_of(&first, Section::Media, start), 1.0);
        let moved = choice("rail-fade", Section::History, start, false);
        let mid = start + Duration::from_millis(30);
        let grown = fill_of(&moved, Section::History, mid);
        assert!(grown > 0.0 && grown < 1.0);
        assert!((fill_of(&moved, Section::Media, mid) - (1.0 - grown)).abs() < 1e-5);
        assert_eq!(fill_of(&moved, Section::Downloads, mid), 0.0);
        let done = start + motion::CONTENT;
        assert_eq!(fill_of(&moved, Section::History, done), 1.0);
        assert_eq!(fill_of(&moved, Section::Media, done), 0.0);
        let still = choice("rail-fade", Section::Media, done, true);
        assert_eq!(fill_of(&still, Section::Media, done), 1.0);
        forget_window("rail-fade");
    }

    #[test]
    fn rail_items_use_the_chrome_radius_and_every_section_animates_on_its_own() {
        assert_eq!(ITEM_RADIUS, 10.0);
        let parts: std::collections::HashSet<&str> =
            Section::ALL.iter().map(|s| bounce_part(*s)).collect();
        assert_eq!(parts.len(), Section::ALL.len());
    }

    #[test]
    fn the_glyph_turns_bold_halfway_through_the_fill_so_both_items_never_look_chosen() {
        assert_eq!(weight_at(0.0), SymbolWeight::Regular);
        assert_eq!(weight_at(0.49), SymbolWeight::Regular);
        assert_eq!(weight_at(0.5), SymbolWeight::Semibold);
        assert_eq!(weight_at(1.0), SymbolWeight::Semibold);
    }

    #[test]
    fn the_rail_items_stack_with_their_gaps() {
        assert_eq!(stack_height(4), 4.0 * 68.0 + 3.0 * 18.0);
        assert_eq!(stack_height(3), 3.0 * 68.0 + 2.0 * 18.0);
        assert_eq!(stack_height(0), 0.0);
    }

    #[test]
    fn up_and_down_move_through_the_sections_and_stop_at_the_ends() {
        let all = &Section::ALL;
        assert_eq!(
            step_section(all, Section::Media, Step::Down),
            Section::Downloads
        );
        assert_eq!(step_section(all, Section::Media, Step::Up), Section::Media);
        assert_eq!(
            step_section(all, Section::History, Step::Down),
            Section::History
        );
        let private = &Section::PRIVATE;
        assert_eq!(
            step_section(private, Section::Downloads, Step::Down),
            Section::History
        );
    }

    #[test]
    fn the_back_button_sits_concentric_in_the_window_corner() {
        assert_eq!(back_radius() + BACK_INSET, WINDOW_CORNER_RADIUS);
        assert!(back_radius() > 0.0);
    }

    #[test]
    fn every_section_has_a_drawn_fallback_glyph() {
        for section in Section::ALL {
            assert!(Icon::ALL.contains(&fallback(section)));
        }
    }
}
