use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_state::actions::ProfilePatch;
use ardia_state::{Action, BrowserState, ProfileId};
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window, div, prelude::*,
};

use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput, focus_input};
use crate::primitives::tokens::type_size;
use crate::scale::px;

pub const PITCH: f32 = crate::library::layout::PROFILE_CARD + crate::library::layout::PROFILE_GAP;
pub const DRAG_START: f32 = 4.0;
pub const DRAG_SLACK: f32 = 8.0;
pub const LIFT_SCALE: f32 = 1.02;
pub const SETTLE: Duration = Duration::from_millis(200);
pub const RENAME_HEIGHT: f32 = 24.0;
pub const RENAME_PAD: f32 = 6.0;
pub const RENAME_RING: f32 = 1.0;
pub const RENAME_RADIUS: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub id: ProfileId,
    pub from: usize,
    pub to: usize,
    pub dx: f32,
    pub started: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    pub from: f32,
    pub to: f32,
    pub start: Instant,
}

#[derive(Default)]
struct Edit {
    renaming: Option<ProfileId>,
    press: Option<(ProfileId, f32)>,
    drag: Option<Drag>,
    shifts: HashMap<ProfileId, Shift>,
    dragged: bool,
}

thread_local! {
    static EDITS: RefCell<HashMap<String, Edit>> = RefCell::new(HashMap::new());
    static SHOWN: RefCell<std::collections::HashSet<String>> =
        RefCell::new(std::collections::HashSet::new());
}

pub fn entering(window: &str, shown: bool) -> bool {
    SHOWN.with(|cell| {
        let mut set = cell.borrow_mut();
        if !shown {
            set.remove(window);
            false
        } else if set.contains(window) {
            false
        } else {
            set.insert(window.to_owned())
        }
    })
}

pub fn focus_list(window_key: &str, emit: &Emit, window: &mut Window, cx: &mut App) {
    emit.send(
        Msg::Library(crate::library::LibraryMsg::Focus(
            crate::library::model::LibraryFocus::List,
        )),
        window,
        cx,
    );
    if let Some(handle) =
        crate::library::panel::focus_of(window_key, crate::library::panel::Scope::List)
    {
        window.focus(&handle, cx);
    }
}

#[derive(IntoElement)]
pub struct TakeFocus {
    pub window_key: String,
    pub emit: Emit,
}

impl RenderOnce for TakeFocus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let TakeFocus { window_key, emit } = self;
        window.defer(cx, move |window, cx| {
            focus_list(&window_key, &emit, window, cx)
        });
        gpui::div()
    }
}

pub fn delete_question(state: &BrowserState, id: &ProfileId) -> Option<crate::host::Confirmation> {
    if state.profile_order.len() <= 1 {
        return None;
    }
    let name = state.profile(id.as_str())?.name.clone();
    Some(crate::settings::delete_profile_question(&name))
}

fn with_edit<R>(window: &str, f: impl FnOnce(&mut Edit) -> R) -> R {
    EDITS.with(|cell| crate::primitives::keyed::with_slot(&mut cell.borrow_mut(), window, f))
}

pub fn forget_window(window: &str) {
    SHOWN.with(|cell| cell.borrow_mut().remove(window));
    EDITS.with(|cell| cell.borrow_mut().remove(window));
}

pub fn renaming(window: &str) -> Option<ProfileId> {
    EDITS.with(|cell| {
        cell.borrow()
            .get(window)
            .and_then(|edit| edit.renaming.clone())
    })
}

pub fn start_rename(window: &str, id: &ProfileId) {
    with_edit(window, |edit| {
        edit.renaming = Some(id.clone());
        edit.press = None;
        edit.drag = None;
    });
}

pub fn stop_rename(window: &str) {
    with_edit(window, |edit| edit.renaming = None);
}

pub fn renamed(state: &BrowserState, id: &ProfileId, text: &str) -> Option<Action> {
    let name = text.trim();
    let profile = state.profile(id.as_str())?;
    (!name.is_empty() && name != profile.name).then(|| Action::UpdateProfile {
        profile: id.clone(),
        patch: ProfilePatch {
            name: Some(name.to_owned()),
            ..ProfilePatch::default()
        },
    })
}

pub fn clamped_offset(from: usize, last: usize, dx: f32) -> f32 {
    let low = -(from as f32) * PITCH - DRAG_SLACK;
    let high = (last.saturating_sub(from)) as f32 * PITCH + DRAG_SLACK;
    dx.clamp(low, high)
}

pub fn target(from: usize, last: usize, dx: f32) -> usize {
    let at = (from as f32 + dx / PITCH).round();
    at.clamp(0.0, last as f32) as usize
}

pub fn shift_of(index: usize, from: usize, to: usize) -> f32 {
    if from < index && index <= to {
        -PITCH
    } else if to <= index && index < from {
        PITCH
    } else {
        0.0
    }
}

pub fn moved<T: Clone>(order: &[T], from: usize, to: usize) -> Vec<T> {
    let mut out = order.to_vec();
    if from < out.len() && to < out.len() && from != to {
        let item = out.remove(from);
        out.insert(to, item);
    }
    out
}

pub fn reordered(
    state: &BrowserState,
    shown: &[ProfileId],
    from: usize,
    to: usize,
) -> Vec<ProfileId> {
    let moved = moved(shown, from, to);
    let mut listed = moved.into_iter();
    state
        .profile_order
        .iter()
        .map(|id| {
            if shown.contains(id) {
                listed.next().unwrap_or_else(|| id.clone())
            } else {
                id.clone()
            }
        })
        .collect()
}

fn eased(shift: &Shift, now: Instant, still: bool) -> f32 {
    if still {
        return shift.to;
    }
    let t = (now.saturating_duration_since(shift.start).as_secs_f64() / SETTLE.as_secs_f64())
        .clamp(0.0, 1.0);
    let k = ardia_theme::motion::ease_out_cubic(t) as f32;
    shift.from + (shift.to - shift.from) * k
}

pub fn offset_of(window: &str, id: &ProfileId, now: Instant, still: bool) -> f32 {
    EDITS.with(|cell| {
        let edits = cell.borrow();
        let Some(edit) = edits.get(window) else {
            return 0.0;
        };
        if let Some(drag) = edit
            .drag
            .as_ref()
            .filter(|drag| drag.started && &drag.id == id)
        {
            return drag.dx;
        }
        edit.shifts
            .get(id)
            .map_or(0.0, |shift| eased(shift, now, still))
    })
}

pub fn lifted(window: &str) -> Option<ProfileId> {
    EDITS.with(|cell| {
        cell.borrow()
            .get(window)
            .and_then(|edit| edit.drag.as_ref())
            .filter(|drag| drag.started)
            .map(|drag| drag.id.clone())
    })
}

pub fn settling(window: &str, now: Instant) -> bool {
    EDITS.with(|cell| {
        cell.borrow().get(window).is_some_and(|edit| {
            edit.drag.as_ref().is_some_and(|drag| drag.started)
                || edit
                    .shifts
                    .values()
                    .any(|shift| now.saturating_duration_since(shift.start) < SETTLE)
        })
    })
}

pub fn press(window: &str, id: &ProfileId, x: f32) {
    with_edit(window, |edit| {
        if edit.renaming.is_none() {
            edit.press = Some((id.clone(), x));
            edit.dragged = false;
        }
    });
}

pub fn drag_to(window: &str, order: &[ProfileId], x: f32, now: Instant, still: bool) -> bool {
    with_edit(window, |edit| {
        let Some((id, origin)) = edit.press.clone() else {
            return false;
        };
        let Some(from) = order.iter().position(|known| known == &id) else {
            return false;
        };
        let raw = x - origin;
        let started = edit.drag.as_ref().is_some_and(|drag| drag.started);
        if !started && raw.abs() <= DRAG_START {
            return false;
        }
        let last = order.len().saturating_sub(1);
        let was = edit.drag.as_ref().map_or(from, |drag| drag.to);
        let to = target(from, last, raw);
        edit.drag = Some(Drag {
            id: id.clone(),
            from,
            to,
            dx: clamped_offset(from, last, raw),
            started: true,
        });
        edit.dragged = true;
        if to != was || !started {
            for (index, other) in order.iter().enumerate() {
                if other == &id {
                    continue;
                }
                let goal = shift_of(index, from, to);
                let current = edit
                    .shifts
                    .get(other)
                    .map_or(0.0, |shift| eased(shift, now, still));
                if edit.shifts.get(other).is_none_or(|shift| shift.to != goal) {
                    edit.shifts.insert(
                        other.clone(),
                        Shift {
                            from: current,
                            to: goal,
                            start: now,
                        },
                    );
                }
            }
        }
        true
    })
}

pub fn release(window: &str, commit: bool, now: Instant, still: bool) -> Option<(usize, usize)> {
    with_edit(window, |edit| {
        edit.press = None;
        let drag = edit.drag.take()?;
        if commit && drag.from != drag.to {
            edit.shifts.clear();
            return Some((drag.from, drag.to));
        }
        let settled: Vec<(ProfileId, f32)> = edit
            .shifts
            .iter()
            .map(|(id, shift)| (id.clone(), eased(shift, now, still)))
            .chain(std::iter::once((drag.id.clone(), drag.dx)))
            .collect();
        for (id, current) in settled {
            edit.shifts.insert(
                id,
                Shift {
                    from: current,
                    to: 0.0,
                    start: now,
                },
            );
        }
        None
    })
}

pub fn take_dragged(window: &str) -> bool {
    with_edit(window, |edit| std::mem::take(&mut edit.dragged))
}

type Namer = std::rc::Rc<dyn Fn(&ProfileId, &str, &App) -> Option<Action>>;

pub struct RenameBox {
    pub input: Entity<TextInput>,
    _events: Subscription,
}

fn style(p: &Palette) -> InputStyle {
    InputStyle {
        text: p.text,
        placeholder: p.text_tertiary,
        caret: p.caret,
        selection: p.selection,
        font_size: type_size::body(),
        weight: FontWeight::SEMIBOLD,
    }
}

fn finish(
    window_key: &str,
    id: &ProfileId,
    text: Option<String>,
    emit: &Emit,
    state: Option<Action>,
    window: &mut Window,
    cx: &mut App,
) {
    if renaming(window_key).as_ref() != Some(id) {
        return;
    }
    stop_rename(window_key);
    if text.is_some()
        && let Some(action) = state
    {
        emit.send(Msg::Store(action), window, cx);
    }
    focus_list(window_key, emit, window, cx);
}

impl RenameBox {
    fn new(
        slot: RenameSlot,
        names: Namer,
        window: &mut Window,
        cx: &mut Context<RenameBox>,
    ) -> RenameBox {
        let RenameSlot {
            id,
            name,
            p,
            emit,
            window_key,
            ..
        } = slot;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(SharedString::new_static("Profile name"), cx);
            input.set_style(style(&p), cx);
            input.set_text(name, false, cx);
            input
        });
        let events = cx.subscribe_in(
            &input,
            window,
            move |_: &mut RenameBox, input, event: &InputEvent, window, cx| match event {
                InputEvent::Submit(_) => {
                    let text = input.read(cx).text().to_owned();
                    let action = names(&id, &text, cx);
                    finish(&window_key, &id, Some(text), &emit, action, window, cx);
                }
                InputEvent::Cancel => finish(&window_key, &id, None, &emit, None, window, cx),
                _ => {}
            },
        );
        RenameBox {
            input,
            _events: events,
        }
    }
}

pub fn rename_field(slot: &RenameSlot, window: &mut Window, cx: &mut App) -> AnyElement {
    let RenameSlot {
        host,
        window_key,
        id,
        name: _,
        p,
        emit,
    } = slot;

    let p = *p;
    let key = SharedString::from(format!(
        "library-profile-rename:{window_key}:{}",
        id.as_str()
    ));
    let host = std::sync::Arc::clone(host);
    let names: Namer =
        std::rc::Rc::new(move |id, text, _| renamed(&host.store().snapshot(), id, text));
    let state = window.use_keyed_state(key, cx, {
        let slot = slot.clone();
        let names = names.clone();
        move |window, cx| RenameBox::new(slot, names, window, cx)
    });
    let input = state.read(cx).input.clone();
    if !input.read(cx).is_focused(window) {
        focus_input(&input, window, cx);
        input.update(cx, |input, cx| input.select_all_text(cx));
    }
    let outside = {
        let input = input.clone();
        let emit = emit.clone();
        let window_key = window_key.to_owned();
        let id = id.clone();
        move |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
            let text = input.read(cx).text().to_owned();
            let action = names(&id, &text, cx);
            finish(&window_key, &id, Some(text), &emit, action, window, cx);
        }
    };
    div()
        .id("library-profile-rename")
        .debug_selector(|| "library-profile-rename".into())
        .flex_1()
        .min_w_0()
        .h(px(RENAME_HEIGHT))
        .ml(px(-RENAME_PAD - RENAME_RING))
        .px(px(RENAME_PAD))
        .flex()
        .items_center()
        .rounded(px(RENAME_RADIUS))
        .bg(p.field)
        .border(px(RENAME_RING))
        .border_color(p.field_border)
        .cursor_text()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(outside)
        .child(input)
        .into_any_element()
}

#[derive(Clone, IntoElement)]
pub struct RenameSlot {
    pub host: std::sync::Arc<dyn crate::host::UiHost>,
    pub window_key: String,
    pub id: ProfileId,
    pub name: String,
    pub p: Palette,
    pub emit: Emit,
}

impl RenderOnce for RenameSlot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        rename_field(&self, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<ProfileId> {
        names.iter().map(|name| ProfileId::new(*name)).collect()
    }

    #[test]
    fn a_drag_follows_the_pointer_within_the_slack_and_snaps_to_the_nearest_slot() {
        assert_eq!(clamped_offset(0, 3, -50.0), -DRAG_SLACK);
        assert_eq!(clamped_offset(3, 3, 900.0), DRAG_SLACK);
        assert_eq!(clamped_offset(1, 3, 100.0), 100.0);
        assert_eq!(target(0, 3, PITCH * 0.49), 0);
        assert_eq!(target(0, 3, PITCH * 0.51), 1);
        assert_eq!(target(1, 3, -PITCH * 4.0), 0);
        assert_eq!(target(1, 3, PITCH * 9.0), 3);
    }

    #[test]
    fn the_cards_between_make_room_on_the_side_the_card_left() {
        assert_eq!(shift_of(1, 0, 2), -PITCH);
        assert_eq!(shift_of(2, 0, 2), -PITCH);
        assert_eq!(shift_of(3, 0, 2), 0.0);
        assert_eq!(shift_of(0, 2, 0), PITCH);
        assert_eq!(shift_of(1, 2, 0), PITCH);
        assert_eq!(shift_of(3, 2, 0), 0.0);
        assert_eq!(moved(&[1, 2, 3, 4], 0, 2), [2, 3, 1, 4]);
        assert_eq!(moved(&[1, 2, 3, 4], 3, 1), [1, 4, 2, 3]);
    }

    #[test]
    fn a_press_becomes_a_drag_only_past_the_start_distance_and_commits_the_move() {
        let window = "drag-test";
        let order = ids(&["a", "b", "c"]);
        let now = Instant::now();
        press(window, &order[0], 100.0);
        assert!(!drag_to(window, &order, 103.0, now, true));
        assert_eq!(lifted(window), None);
        assert!(drag_to(window, &order, 100.0 + PITCH * 1.2, now, true));
        assert_eq!(lifted(window), Some(order[0].clone()));
        assert_eq!(offset_of(window, &order[1], now, true), -PITCH);
        assert_eq!(offset_of(window, &order[2], now, true), 0.0);
        assert_eq!(release(window, true, now, true), Some((0, 1)));
        assert!(take_dragged(window));
        assert!(!take_dragged(window));
        forget_window(window);
    }

    #[test]
    fn a_cancelled_drag_settles_every_card_back_home() {
        let window = "drag-cancel";
        let order = ids(&["a", "b", "c"]);
        let now = Instant::now();
        press(window, &order[2], 500.0);
        assert!(drag_to(window, &order, 500.0 - PITCH * 2.0, now, true));
        assert_eq!(release(window, false, now, true), None);
        for id in &order {
            assert_eq!(offset_of(window, id, now + SETTLE, false), 0.0);
        }
        assert!(!settling(window, now + SETTLE));
        forget_window(window);
    }

    #[test]
    fn a_rename_keeps_the_profile_order_and_ignores_empty_or_unchanged_names() {
        let store = ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("library-rename"),
        );
        for name in ["Home", "Work"] {
            store
                .dispatch(Action::CreateProfile {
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
        assert_eq!(renamed(&state, &work, "  "), None);
        assert_eq!(renamed(&state, &work, "Work"), None);
        assert!(matches!(
            renamed(&state, &work, " Office "),
            Some(Action::UpdateProfile { patch: ProfilePatch { name: Some(name), .. }, .. }) if name == "Office"
        ));
        let shown: Vec<ProfileId> = state
            .profile_order
            .iter()
            .filter(|id| !id.is_incognito())
            .cloned()
            .collect();
        let order = reordered(&state, &shown, 0, shown.len() - 1);
        assert_eq!(order.len(), state.profile_order.len());
        assert_eq!(order.last(), shown.first());
    }

    #[test]
    fn starting_a_rename_drops_any_press_in_progress() {
        let window = "rename-press";
        let id = ProfileId::new("a");
        press(window, &id, 10.0);
        start_rename(window, &id);
        assert_eq!(renaming(window), Some(id.clone()));
        assert!(!drag_to(
            window,
            std::slice::from_ref(&id),
            200.0,
            Instant::now(),
            true
        ));
        stop_rename(window);
        assert_eq!(renaming(window), None);
        forget_window(window);
    }
}
