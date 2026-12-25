use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::{Rc, Weak};

use ardia_shell::{NativeWidget, WidgetContext, WidgetEmitter};
use ardia_theme::tokens::opacity;
use gpui::{
    AnyElement, App, Bounds, CursorStyle, EntityId, HighlightStyle, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, StyledText,
    TextLayout, Window, div, prelude::*,
};
use serde_json::{Value, json};

use super::{clip, color, color_field, styled};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::text_editing::word_range_at;

const MAX_TEXT_BYTES: usize = 64 * 1024;
const MAX_MARKS: usize = 512;

#[derive(Clone, Copy, PartialEq)]
struct Asked {
    select: Option<u64>,
    clear: Option<u64>,
}

type GroupKey = (EntityId, SharedString);

thread_local! {
    static GROUPS: RefCell<HashMap<GroupKey, Weak<RefCell<Group>>>> = RefCell::default();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    order: u32,
    index: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unit {
    #[default]
    Character,
    Word,
    Paragraph,
}

struct Leaf {
    owner: Rc<()>,
    text: SharedString,
    layout: TextLayout,
    bounds: Bounds<Pixels>,
}

#[derive(Default)]
struct Group {
    leaves: BTreeMap<u32, Leaf>,
    anchor: Option<Range<Spot>>,
    selected: Option<Range<Spot>>,
    unit: Unit,
    lead: Option<u32>,
    done: Option<Asked>,
}

fn group_of(key: GroupKey) -> Rc<RefCell<Group>> {
    GROUPS.with_borrow_mut(|groups| {
        if let Some(group) = groups.get(&key).and_then(Weak::upgrade) {
            return group;
        }
        groups.retain(|_, group| group.strong_count() > 0);
        let group = Rc::<RefCell<Group>>::default();
        groups.insert(key, Rc::downgrade(&group));
        group
    })
}

fn unit_around(text: &str, index: usize, unit: Unit) -> Range<usize> {
    match unit {
        Unit::Character => index..index,
        Unit::Word => word_range_at(text, index),
        Unit::Paragraph => {
            let start = text[..index].rfind('\n').map_or(0, |at| at + 1);
            let end = text[index..].find('\n').map_or(text.len(), |at| index + at);
            start..end
        }
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn byte_of_utf16(text: &str, offset: usize) -> usize {
    let mut seen = 0;
    for (byte, character) in text.char_indices() {
        if seen >= offset {
            return byte;
        }
        seen += character.len_utf16();
    }
    text.len()
}

fn joined(anchor: &Range<Spot>, head: &Range<Spot>) -> Range<Spot> {
    anchor.start.min(head.start)..anchor.end.max(head.end)
}

fn part_of(selected: &Range<Spot>, order: u32, len: usize) -> Option<Range<usize>> {
    if order < selected.start.order || order > selected.end.order {
        return None;
    }
    let start = if order == selected.start.order {
        selected.start.index.min(len)
    } else {
        0
    };
    let end = if order == selected.end.order {
        selected.end.index.min(len)
    } else {
        len
    };
    (start < end).then_some(start..end)
}

fn painted_runs(
    text: &str,
    marks: &[(Range<usize>, Hsla)],
    selected: Option<(Range<usize>, Hsla)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut edges = vec![0, text.len()];
    for (range, _) in marks.iter().chain(selected.as_ref()) {
        edges.extend([range.start, range.end]);
    }
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .filter_map(|edge| {
            let range = edge[0]..edge[1];
            let covers = |(over, _): &&(Range<usize>, Hsla)| {
                over.start <= range.start && over.end >= range.end
            };
            let ink = selected
                .iter()
                .find(covers)
                .or_else(|| marks.iter().rev().find(covers))?
                .1;
            Some((
                range,
                HighlightStyle {
                    background_color: Some(ink),
                    ..HighlightStyle::default()
                },
            ))
        })
        .collect()
}

impl Group {
    fn spot_at(&self, position: Point<Pixels>) -> Option<Spot> {
        let off = |start: Pixels, at: Pixels, end: Pixels| {
            f32::from((start - at).max(at - end).max(gpui::px(0.)))
        };
        let across = |leaf: &Leaf| off(leaf.bounds.left(), position.x, leaf.bounds.right());
        let down = |leaf: &Leaf| off(leaf.bounds.top(), position.y, leaf.bounds.bottom());
        let (order, leaf) = self.leaves.iter().min_by(|(_, a), (_, b)| {
            down(a)
                .total_cmp(&down(b))
                .then(across(a).total_cmp(&across(b)))
        })?;
        let index = if position.y > leaf.bounds.bottom() {
            leaf.text.len()
        } else {
            match leaf.layout.index_for_position(position) {
                Ok(index) | Err(index) => index.min(leaf.text.len()),
            }
        };
        let index = (0..=index)
            .rev()
            .find(|at| leaf.text.is_char_boundary(*at))
            .unwrap_or(0);
        Some(Spot {
            order: *order,
            index,
        })
    }

    fn around(&self, spot: Spot) -> Range<Spot> {
        let range = self
            .leaves
            .get(&spot.order)
            .map_or(0..0, |leaf| unit_around(&leaf.text, spot.index, self.unit));
        let at = |index| Spot {
            order: spot.order,
            index,
        };
        at(range.start)..at(range.end)
    }

    fn press(&mut self, spot: Spot, clicks: usize, extend: bool) {
        self.unit = match clicks {
            0 | 1 => Unit::Character,
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        let head = self.around(spot);
        if !extend || self.anchor.is_none() {
            self.anchor = Some(head.clone());
        }
        self.extend_to(head);
    }

    fn extend_to(&mut self, head: Range<Spot>) -> bool {
        let next = self
            .anchor
            .as_ref()
            .map(|anchor| joined(anchor, &head))
            .filter(|range| range.start < range.end);
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    fn select_all(&mut self) {
        let ends = self
            .leaves
            .first_key_value()
            .zip(self.leaves.last_key_value());
        self.selected = ends.map(|((first, _), (last, leaf))| {
            Spot {
                order: *first,
                index: 0,
            }..Spot {
                order: *last,
                index: leaf.text.len(),
            }
        });
        self.anchor = self.selected.clone();
    }

    fn clear(&mut self) {
        self.anchor = None;
        self.selected = None;
        self.lead = None;
    }

    fn remove(&mut self, order: u32, owner: &Rc<()>) {
        let own = |leaf: &Leaf| Rc::ptr_eq(&leaf.owner, owner);
        if self.leaves.get(&order).is_some_and(own) {
            self.leaves.remove(&order);
        }
    }

    fn forget_changed_text(&mut self, order: u32, text: &str) -> bool {
        let touched = |range: &Option<Range<Spot>>| {
            range
                .as_ref()
                .is_some_and(|range| (range.start.order..=range.end.order).contains(&order))
        };
        let changed = self
            .leaves
            .get(&order)
            .is_some_and(|leaf| leaf.text.as_ref() != text);
        let forgets = changed && (touched(&self.anchor) || touched(&self.selected));
        if forgets {
            self.clear();
        }
        forgets
    }

    fn payload(&self, pressed: bool) -> Value {
        let Some(selected) = &self.selected else {
            return json!({ "text": "", "parts": [], "x": 0, "y": 0, "width": 0, "height": 0, "pressed": pressed });
        };
        let mut parts = Vec::new();
        let mut texts = Vec::new();
        let mut area: Option<Bounds<Pixels>> = None;
        for (order, leaf) in &self.leaves {
            let Some(range) = part_of(selected, *order, leaf.text.len()) else {
                continue;
            };
            let Some(text) = leaf.text.get(range.clone()) else {
                continue;
            };
            parts.push(json!({
                "order": order,
                "start": utf16_len(&leaf.text[..range.start]),
                "end": utf16_len(&leaf.text[..range.end]),
                "text": text,
            }));
            texts.push(text);
            let line = leaf.layout.line_height();
            let from = start_of(&leaf.layout, text, range.start);
            let to = leaf.layout.position_for_index(range.end);
            if let (Some(from), Some(to)) = (from, to) {
                let one_line = (to.y - from.y).abs() < line / 2.;
                let left = if one_line { from.x } else { leaf.bounds.left() };
                let right = if one_line { to.x } else { leaf.bounds.right() };
                let part = Bounds::from_corners(
                    gpui::point(left, from.y),
                    gpui::point(right, to.y + line),
                );
                area = Some(area.map_or(part, |area| area.union(&part)));
            }
        }
        let origin = self
            .leaves
            .first_key_value()
            .map_or(Point::default(), |(_, leaf)| leaf.bounds.origin);
        let area = area.unwrap_or_default();
        json!({
            "text": texts.join("\n\n"),
            "parts": parts,
            "x": f32::from(area.origin.x - origin.x),
            "y": f32::from(area.origin.y - origin.y),
            "width": f32::from(area.size.width),
            "height": f32::from(area.size.height),
            "pressed": pressed,
        })
    }
}

fn start_of(layout: &TextLayout, text: &str, start: usize) -> Option<Point<Pixels>> {
    let before = layout.position_for_index(start)?;
    let next = start + text.chars().next().map_or(0, char::len_utf8);
    let after = layout.position_for_index(next)?;
    if after.y > before.y {
        return Some(gpui::point(layout.bounds().left(), after.y));
    }
    Some(before)
}

struct LeafState {
    owner: Rc<()>,
    group: Rc<RefCell<Group>>,
    name: SharedString,
    order: u32,
    asked: Option<Asked>,
}

impl LeafState {
    fn follow(&mut self, view: EntityId, name: SharedString, order: u32) {
        if self.order == order && self.name == name {
            return;
        }
        self.group.borrow_mut().remove(self.order, &self.owner);
        if self.name != name {
            self.group = group_of((view, name.clone()));
            self.name = name;
            self.asked = None;
        }
        self.order = order;
    }

    fn newly_asked(&mut self, asked: Asked) -> (bool, bool) {
        let before = self.asked.replace(asked).unwrap_or(asked);
        if before == asked || self.group.borrow_mut().done.replace(asked) == Some(asked) {
            return (false, false);
        }
        let new = |before: Option<u64>, now: Option<u64>| now.is_some() && before != now;
        (
            new(before.select, asked.select),
            new(before.clear, asked.clear),
        )
    }
}

impl Drop for LeafState {
    fn drop(&mut self) {
        if let Ok(mut group) = self.group.try_borrow_mut() {
            group.remove(self.order, &self.owner);
        }
    }
}

fn nonce(cx: &WidgetContext<'_>, name: &str) -> Option<u64> {
    cx.prop_f64(name).map(f64::to_bits)
}

fn marks_of(cx: &WidgetContext<'_>, text: &str) -> Vec<(Range<usize>, Hsla)> {
    let offset = |mark: &Value, name: &str| {
        let at = mark.get(name)?.as_f64().filter(|at| at.is_finite())?;
        Some(byte_of_utf16(text, at.max(0.0) as usize))
    };
    cx.props
        .get("marks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_MARKS)
        .filter_map(|mark| {
            let range = offset(mark, "start")?..offset(mark, "end")?;
            let ink = color_field(mark, "color", cx.palette)?;
            (range.start < range.end).then_some((range, ink))
        })
        .collect()
}

fn follow_drag(
    window: &mut Window,
    group: Rc<RefCell<Group>>,
    order: u32,
    emitter: WidgetEmitter,
    view: EntityId,
) {
    let moving = Rc::clone(&group);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, app| {
        if !phase.capture() || moving.borrow().lead != Some(order) {
            return;
        }
        let mut group = moving.borrow_mut();
        if event.pressed_button != Some(MouseButton::Left) {
            group.lead = None;
            return;
        }
        if let Some(spot) = group.spot_at(event.position) {
            let head = group.around(spot);
            if group.extend_to(head) {
                app.notify(view);
            }
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, app| {
        if !phase.capture()
            || event.button != MouseButton::Left
            || group.borrow().lead != Some(order)
        {
            return;
        }
        let payload = {
            let mut group = group.borrow_mut();
            group.lead = None;
            group.payload(false)
        };
        emitter.emit("selection", &payload);
        app.notify(view);
    });
}

pub struct SelectableTextWidget;

impl NativeWidget for SelectableTextWidget {
    fn props_type(&self) -> &str {
        "{ text: string; group: string; order: number; marks?: Array<{ start: number; end: number; color: string }>; selectNonce?: number; clearNonce?: number }"
    }

    fn events(&self) -> &[(&'static str, &'static str)] {
        &[(
            "selection",
            "{ text: string; parts: Array<{ order: number; start: number; end: number; text: string }>; x: number; y: number; width: number; height: number; pressed: boolean }",
        )]
    }

    fn doc(&self) -> Option<&str> {
        Some(
            "Text the reader can select by dragging, double-clicking a word or triple-clicking a paragraph. Widgets of one view that share a group select as one text in their order, a whole number each uses once. selection reports the text, its UTF-16 ranges and its box measured from the group's first widget. order goes up to 1000000 and the first 512 marks are painted. A new selectNonce selects everything and a new clearNonce nothing.",
        )
    }

    fn render(&self, cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
        let text =
            SharedString::from(clip(cx.prop_str("text").unwrap_or(""), MAX_TEXT_BYTES).to_owned());
        let name = SharedString::from(cx.prop_str("group").unwrap_or("").to_owned());
        let order = cx
            .prop_f64("order")
            .map_or(0, |order| order.clamp(0.0, 1.0e6) as u32);
        let view = window.current_view();
        let state = window.use_keyed_state(cx.id.clone(), app, |_, _| LeafState {
            owner: Rc::default(),
            group: group_of((view, name.clone())),
            name: name.clone(),
            order,
            asked: None,
        });
        let asked = Asked {
            select: nonce(&cx, "selectNonce"),
            clear: nonce(&cx, "clearNonce"),
        };
        let (group, owner, (selects, clears)) = state.update(app, |leaf, _| {
            leaf.follow(view, name.clone(), order);
            let new = leaf.newly_asked(asked);
            (Rc::clone(&leaf.group), Rc::clone(&leaf.owner), new)
        });
        let emitter = cx.emitter.clone();
        let forgot = group.borrow_mut().forget_changed_text(order, &text);
        if selects || clears || forgot {
            let group = Rc::clone(&group);
            let emitter = emitter.clone();
            window.defer(app, move |_, app| {
                let payload = {
                    let mut group = group.borrow_mut();
                    group.done = None;
                    if selects {
                        group.select_all();
                    } else if clears {
                        group.clear();
                    }
                    group.payload(false)
                };
                emitter.emit("selection", &payload);
                app.notify(view);
            });
        }
        let mut wash = cx
            .palette
            .get("selection")
            .unwrap_or_else(|| color(&cx, "accent"));
        wash.a = opacity::TINT_HOVER;
        let selected = group
            .borrow()
            .selected
            .as_ref()
            .and_then(|selected| part_of(selected, order, text.len()))
            .filter(|range| text.is_char_boundary(range.start) && text.is_char_boundary(range.end))
            .map(|range| (range, wash));
        let marks = marks_of(&cx, &text);
        let styled_text =
            StyledText::new(text.clone()).with_highlights(painted_runs(&text, &marks, selected));
        let layout = styled_text.layout().clone();
        let pressed = Rc::clone(&group);
        let press_emitter = emitter.clone();
        let click_name = format!("shell-selectable:{}", state.entity_id());
        styled(
            div()
                .id(cx.id)
                .a11y_raw(Role::Label, text.clone())
                .aria_pressable()
                .debug_selector(|| "shell-selectable-text".to_owned())
                .relative()
                .cursor(CursorStyle::IBeam)
                .on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, app| {
                        let clicks = crate::click_chain::down(&click_name, event, window);
                        let payload = {
                            let mut group = pressed.borrow_mut();
                            let Some(spot) = group.spot_at(event.position) else {
                                return;
                            };
                            group.press(spot, clicks, event.modifiers.shift);
                            group.lead = Some(order);
                            group.payload(true)
                        };
                        press_emitter.emit("selection", &payload);
                        app.notify(view);
                    },
                ),
            cx.style,
        )
        .child(styled_text)
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    group.borrow_mut().leaves.insert(
                        order,
                        Leaf {
                            owner,
                            text,
                            layout,
                            bounds,
                        },
                    );
                    follow_drag(window, group, order, emitter, view);
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(order: u32, index: usize) -> Spot {
        Spot { order, index }
    }

    #[test]
    fn a_selection_across_paragraphs_takes_the_ends_it_touches_and_all_between() {
        let selected = spot(1, 4)..spot(3, 2);
        assert_eq!(part_of(&selected, 0, 9), None);
        assert_eq!(part_of(&selected, 1, 9), Some(4..9));
        assert_eq!(part_of(&selected, 2, 9), Some(0..9));
        assert_eq!(part_of(&selected, 3, 9), Some(0..2));
        assert_eq!(part_of(&selected, 4, 9), None);
        assert_eq!(part_of(&(spot(1, 9)..spot(2, 0)), 1, 9), None);
    }

    #[test]
    fn dragging_back_past_the_first_word_keeps_that_word() {
        let anchor = spot(2, 6)..spot(2, 11);
        assert_eq!(
            joined(&anchor, &(spot(2, 0)..spot(2, 5))),
            spot(2, 0)..spot(2, 11)
        );
        assert_eq!(
            joined(&anchor, &(spot(3, 0)..spot(3, 4))),
            spot(2, 6)..spot(3, 4)
        );
    }

    #[test]
    fn a_third_click_takes_the_paragraph_around_it() {
        let text = "First one\n\nSecond é";
        assert_eq!(unit_around(text, 3, Unit::Paragraph), 0..9);
        assert_eq!(unit_around(text, 9, Unit::Paragraph), 0..9);
        assert_eq!(unit_around(text, 10, Unit::Paragraph), 10..10);
        assert_eq!(unit_around(text, 13, Unit::Paragraph), 11..text.len());
        assert_eq!(unit_around("one", 3, Unit::Paragraph), 0..3);
    }

    #[test]
    fn widgets_in_a_group_ask_once_and_only_when_their_own_nonce_changes() {
        let group = Rc::<RefCell<Group>>::default();
        let leaf = |order| LeafState {
            owner: Rc::default(),
            group: Rc::clone(&group),
            name: "read".into(),
            order,
            asked: None,
        };
        let asks = |select: Option<u64>| Asked {
            select,
            clear: None,
        };
        let (mut first, mut second) = (leaf(0), leaf(1));
        for _ in 0..3 {
            assert_eq!(first.newly_asked(asks(Some(0))), (false, false));
            assert_eq!(second.newly_asked(asks(None)), (false, false));
        }
        assert_eq!(first.newly_asked(asks(Some(1))), (true, false));
        assert_eq!(second.newly_asked(asks(None)), (false, false));
        assert_eq!(first.newly_asked(asks(Some(2))), (true, false));
        assert_eq!(second.newly_asked(asks(Some(2))), (false, false));
        group.borrow_mut().done = None;
        assert_eq!(second.newly_asked(asks(Some(3))), (true, false));
        let clears = Asked {
            select: None,
            clear: Some(1),
        };
        assert_eq!(first.newly_asked(clears), (false, true));
    }

    #[test]
    fn offsets_count_utf16_like_javascript() {
        let text = "a😀é";
        assert_eq!(byte_of_utf16(text, 1), 1);
        assert_eq!(byte_of_utf16(text, 3), 5);
        assert_eq!(byte_of_utf16(text, 99), text.len());
        assert_eq!(utf16_len(text), 4);
        assert!((0..9).all(|at| text.is_char_boundary(byte_of_utf16(text, at))));
    }

    #[test]
    fn overlapping_marks_and_the_selection_paint_as_separate_runs() {
        let (yellow, blue, wash) = (gpui::yellow(), gpui::blue(), gpui::red());
        let runs = painted_runs(
            "abcdefghij",
            &[(0..4, yellow), (2..6, blue)],
            Some((5..8, wash)),
        );
        let seen: Vec<_> = runs
            .iter()
            .map(|(range, style)| (range.clone(), style.background_color.unwrap()))
            .collect();
        assert_eq!(
            seen,
            vec![
                (0..2, yellow),
                (2..4, blue),
                (4..5, blue),
                (5..6, wash),
                (6..8, wash)
            ]
        );
    }
}
