use ardia_theme::ProfileColor;
use gpui::{
    AccessibleAction, DispatchPhase, Div, KeyDownEvent, MouseMoveEvent, MouseUpEvent, Point,
    Stateful,
};

use super::*;
use crate::window::swipe_overlay::SwipeHaptic;

pub(super) enum Tick {
    AddColor,
    Snap,
    Mark(f64),
}

impl Tick {
    pub(super) fn play(self, host: &dyn crate::host::UiHost) {
        if cfg!(test) || crate::window::keeps_key_look() {
            return;
        }
        let (pattern, _level) = match self {
            Self::AddColor => (SwipeHaptic::Generic, 0.),
            Self::Snap => (SwipeHaptic::Alignment, 0.),
            Self::Mark(level) => (SwipeHaptic::Generic, level),
        };
        #[cfg(target_os = "macos")]
        if super::actuator::click(_level) {
            return;
        }
        host.swipe_haptic(pattern);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Color(usize),
    Intensity,
    Grain,
    Blur,
    Lightness(usize),
    Direction,
}

impl Part {
    pub(super) fn value(self, look: &ThemeLook) -> f64 {
        match self {
            Self::Intensity => look.intensity,
            Self::Grain => look.grain,
            Self::Blur => look.translucency,
            Self::Lightness(i) => look.stops.get(i).map_or(0., stop_lightness),
            Self::Direction => look.angle(),
            Self::Color(i) => look
                .stops
                .get(i)
                .map_or(0., |s| angle(s).to_degrees().rem_euclid(360.)),
        }
    }

    fn set(self, look: &mut ThemeLook, value: f64) {
        match self {
            Self::Intensity => look.intensity = value,
            Self::Grain => look.grain = value,
            Self::Blur => look.translucency = value,
            Self::Lightness(i) => *look = look.with_stop_lightness(i, value),
            Self::Direction => *look = look.with_angle(value),
            Self::Color(_) => unreachable!(),
        }
    }

    fn feedback(self, host: &dyn crate::host::UiHost, old: f64, new: f64) {
        if old == new {
            return;
        }
        let (divisions, step, strength) = match self {
            Self::Intensity => (5, 0.2, 1.),
            Self::Grain => (10, 0.1, 0.5),
            _ => return,
        };
        let range = old.min(new)..=old.max(new);
        let mut marks = (0..=divisions)
            .map(|i| f64::from(i) * step)
            .filter(|mark| range.contains(mark));
        let mark = if new > old {
            marks.next_back()
        } else {
            marks.next()
        };
        if let Some(level) = mark {
            Tick::Mark(level * strength).play(host);
        }
    }
}

fn angle(stop: &ThemeStop) -> f64 {
    (stop.y - 0.5).atan2(stop.x - 0.5)
}

fn spread(look: &ThemeLook) -> f64 {
    look.stops.get(1).map_or(40_f64.to_radians(), |second| {
        let delta = angle(second) - angle(&look.stops[0]);
        delta.sin().atan2(delta.cos()).abs()
    })
}

fn fan(mut look: ThemeLook, spread: f64) -> ThemeLook {
    let first = &look.stops[0];
    let hue = angle(first);
    let radius = (first.x - 0.5).hypot(first.y - 0.5).clamp(0.25, 0.5);
    let spread = spread.clamp(8_f64.to_radians(), 150_f64.to_radians());
    for (index, stop) in look.stops.iter_mut().enumerate().skip(1) {
        let (sin, cos) = (hue + if index == 1 { spread } else { -spread }).sin_cos();
        let lightness = stop_lightness(stop);
        stop.x = 0.5 + cos * radius;
        stop.y = 0.5 + sin * radius;
        stop.color = ThemeColor {
            a: stop.color.a,
            ..pad_color(stop.x, stop.y, lightness)
        };
    }
    look
}

pub(super) fn add_color(look: &ThemeLook, independent: bool) -> ThemeLook {
    let next = look.with_added_stop();
    if independent || look.stops.is_empty() || next.stops.len() == look.stops.len() {
        return next;
    }
    fan(next, spread(look))
}

fn linked(look: &ThemeLook, index: usize, target: Position, independent: bool) -> ThemeLook {
    if independent || look.stops.len() <= 1 {
        return look.with_stop_at(index, target.0, target.1);
    }
    if index == 0 {
        return fan(look.with_stop_at(0, target.0, target.1), spread(look));
    }
    let delta = (target.1 - 0.5).atan2(target.0 - 0.5) - angle(&look.stops[0]);
    let turn = delta.sin().atan2(delta.cos());
    fan(look.clone(), if index == 1 { turn } else { -turn })
}

pub(super) fn magnets() -> impl Iterator<Item = (ProfileColor, f64, f64)> {
    static POINTS: OnceLock<Vec<(ProfileColor, f64, f64)>> = OnceLock::new();
    POINTS
        .get_or_init(|| {
            ProfileColor::ALL
                .into_iter()
                .map(|color| {
                    let (x, y) = pad_position(ThemeColor::from_rgba(color.spec().swatch));
                    (color, x, y)
                })
                .collect()
        })
        .iter()
        .copied()
}

type Position = (f64, f64);

fn local(point: Point<Pixels>, bounds: Bounds<Pixels>) -> Position {
    (
        f64::from(f32::from(point.x - bounds.left()) / f32::from(bounds.size.width).max(1.)),
        f64::from(f32::from(point.y - bounds.top()) / f32::from(bounds.size.height).max(1.)),
    )
}

struct Drag {
    owner: gpui::EntityId,
    profile: SharedString,
    shown: ResolveLook,
    draft: Option<Arc<ProfileTheme>>,
    part: Part,
    bounds: Bounds<Pixels>,
    before: ProfileTheme,
    start: Option<ProfileTheme>,
    change: Change,
    host: Arc<dyn crate::host::UiHost>,
    last: Option<f64>,
    grab: Option<Position>,
    independent: bool,
    snapped: Option<ProfileColor>,
    horizontal: bool,
}

impl Drag {
    fn sample(&mut self, point: Point<Pixels>) -> ProfileTheme {
        let (x, y) = local(point, self.bounds);
        let width = f64::from(crate::scale::points(self.bounds.size.width));
        let mut next = self.before.clone();
        if let Part::Color(index) = self.part {
            let (dx, dy) = self.grab.unwrap_or_default();
            let target = inside_circle((x - dx, y - dy));
            let original = &self.before.look.stops[index];
            if self.grab.is_some()
                && snap_point_to_start(target, (original.x, original.y), width)
                    == (original.x, original.y)
            {
                self.snapped = None;
                return next;
            }
            let snap = (next.look.stops.len() == 1 && !self.independent)
                .then(|| {
                    magnets()
                        .map(|(color, sx, sy)| (color, (sx - target.0).hypot(sy - target.1)))
                        .filter(|(_, d)| *d * width <= 7.)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|p| p.0)
                })
                .flatten();
            if let Some(color) = snap {
                if self.snapped != snap {
                    Tick::Snap.play(self.host.as_ref());
                }
                next.look = next
                    .look
                    .with_stop_color(index, ThemeColor::from_rgba(color.spec().swatch));
            } else {
                let home = self.start.as_ref().and_then(|s| s.look.stops.get(index));
                let target =
                    home.map_or(target, |s| snap_point_to_start(target, (s.x, s.y), width));
                next.look = linked(&self.before.look, index, target, self.independent);
            }
            self.snapped = snap;
        } else {
            if (y - 0.5).abs() > 0.15 {
                self.horizontal = false;
            }
            let value = match self.part {
                Part::Direction => dial_angle(x - 0.5, y - 0.5),
                Part::Grain if !self.horizontal => {
                    let (dx, dy) = self.grab.unwrap_or_default();
                    let turn = (x - dx - 0.5)
                        .atan2(0.5 - y + dy)
                        .rem_euclid(std::f64::consts::TAU)
                        / std::f64::consts::TAU;
                    let last = self.last.unwrap_or(self.before.look.grain);
                    if last > 0.75 && turn < 0.25 {
                        1.
                    } else if last < 0.25 && turn > 0.75 {
                        0.
                    } else {
                        turn
                    }
                }
                _ => {
                    let inset = f64::from(if self.part == Part::Intensity {
                        surface::WAVE_THUMB / 2.
                    } else {
                        THUMB / 2.
                    });
                    ((x * width - inset) / (width - 2. * inset).max(1.)).clamp(0., 1.)
                }
            };
            let value = match (self.part, &self.start) {
                (Part::Grain, _) => (value * 20.).round() / 20.,
                (Part::Direction, _) | (_, None) => value,
                (_, Some(start)) => snap_to_start(value, self.part.value(&start.look), width),
            };
            if let Some(last) = self.last.replace(value) {
                self.part.feedback(self.host.as_ref(), last, value);
            }
            self.part.set(&mut next.look, value);
        }
        next
    }

    fn preview(&mut self, point: Point<Pixels>, cx: &mut App) {
        let next = self.sample(point);
        if self.draft.as_deref() != Some(&next) {
            let next = Arc::new(next);
            LiveTheme::show(
                self.owner,
                &self.profile,
                next.clone(),
                (self.shown)(&next),
                cx,
            );
            self.draft = Some(next);
        }
    }

    fn finish(mut self, point: Option<Point<Pixels>>, window: &mut Window, cx: &mut App) {
        LiveTheme::clear(self.owner, cx);
        let next = match point {
            Some(point) => self.sample(point),
            None => self.before,
        };
        (self.change)(next, true, window, cx);
    }
}

#[derive(Clone)]
pub(super) struct Gesture {
    drag: gpui::Entity<Option<Drag>>,
    active: Option<Part>,
    pub(super) tool: Tool,
    pub(super) independent: bool,
}

impl Gesture {
    pub(super) fn for_editor(
        id: SharedString,
        options: Options,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let drag =
            window.use_keyed_state(id, cx, |window, cx: &mut gpui::Context<Option<Drag>>| {
                cx.on_release(|drag, cx| {
                    if let Some(drag) = drag {
                        LiveTheme::clear(drag.owner, cx);
                    }
                })
                .detach();
                cx.observe_window_activation(window, |drag, window, cx| {
                    if !window.is_window_active()
                        && let Some(drag) = drag.take()
                    {
                        drag.finish(None, window, cx);
                        window.refresh();
                    }
                })
                .detach();
                None
            });
        let active = drag.read(cx).as_ref().map(|d| d.part);
        Self {
            drag,
            active,
            tool: options.tool,
            independent: options.independent,
        }
    }

    pub(super) fn draft<'a>(&self, cx: &'a App) -> Option<&'a ProfileTheme> {
        self.drag.read(cx).as_ref()?.draft.as_deref()
    }

    pub(super) fn held(&self, part: Part) -> bool {
        self.active == Some(part)
    }

    pub(super) fn dragging_color(&self) -> bool {
        matches!(self.active, Some(Part::Color(_)))
    }

    pub(super) fn cancel(&self, window: &mut Window, cx: &mut App) {
        if self.drag.read(cx).is_some()
            && let Some(drag) = self.drag.update(cx, |drag, _| drag.take())
        {
            drag.finish(None, window, cx);
            window.refresh();
            cx.stop_propagation();
        }
    }

    pub(super) fn capture(&self) -> impl IntoElement {
        let moved = self.clone();
        let up = self.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    if !e.dragging() {
                        moved.cancel(window, cx);
                    } else if moved.drag.read(cx).is_some() {
                        moved.drag.update(cx, |drag, cx| {
                            if let Some(d) = drag {
                                d.preview(e.position, cx);
                                window.hold_interactive_motion();
                                window.refresh();
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && let Some(d) = up.drag.update(cx, |drag, _| drag.take())
                    {
                        d.finish(Some(e.position), window, cx);
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    pub(super) fn bind(
        &self,
        control: Stateful<Div>,
        part: Part,
        editor: &ThemeEditor,
        centers: Option<[Option<Position>; MAX_THEME_STOPS]>,
    ) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let recorded = bounds.clone();
        let gesture = self.clone();
        let read = editor.read_theme();
        let host = editor.host.clone();
        let subject = editor.subject.clone();
        let shown = editor.shown.clone();
        let select = editor.on_select.clone();
        let change = editor.on_change.clone();
        let start = editor.start.clone();
        control
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| recorded.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
            .on_mouse_down(MouseButton::Left, move |e, window, cx| {
                let before = read();
                let start = start.as_ref().filter(|s| {
                    !matches!(part, Part::Lightness(_) | Part::Color(_))
                        || s.look.stops.len() == before.look.stops.len()
                });
                let bounds = if matches!(part, Part::Color(_)) {
                    bounds.get().inset(px(surface::INSET))
                } else {
                    bounds.get()
                };
                let pointer = local(e.position, bounds);
                let mut part = part;
                let mut grab = None;
                if matches!(part, Part::Color(_)) {
                    let hit = before
                        .look
                        .stops
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let (x, y) = centers
                                .as_ref()
                                .and_then(|c| c.get(i).copied().flatten())
                                .unwrap_or((s.x, s.y));
                            let offset = (pointer.0 - x, pointer.1 - y);
                            (
                                i,
                                offset,
                                offset.0.hypot(offset.1)
                                    * f64::from(crate::scale::points(bounds.size.width)),
                            )
                        })
                        .filter(|(i, _, d)| *d <= f64::from(diameter(*i) / 2. + 5.))
                        .min_by(|a, b| a.2.total_cmp(&b.2));
                    let index = hit.map_or(0, |h| h.0);
                    if before.look.stops.is_empty() {
                        return;
                    }
                    select(index, window, cx);
                    part = Part::Color(index);
                    grab = hit.map(|h| h.1);
                }
                if part == Part::Grain {
                    let turn = before.look.grain * std::f64::consts::TAU;
                    let radius = f64::from(surface::GRAIN_RADIUS / surface::GRAIN);
                    let dx = pointer.0 - 0.5 - turn.sin() * radius;
                    let dy = pointer.1 - 0.5 + turn.cos() * radius;
                    if dx.hypot(dy) < 0.14 {
                        grab = Some((dx, dy));
                    }
                }
                let mut drag = Drag {
                    owner: gesture.drag.entity_id(),
                    profile: subject.clone(),
                    shown: shown.clone(),
                    draft: None,
                    part,
                    bounds,
                    before: before.clone(),
                    start: start.cloned(),
                    change: change.clone(),
                    host: host.clone(),
                    last: (part != Part::Grain || grab.is_some()).then(|| part.value(&before.look)),
                    grab,
                    independent: (gesture.independent && before.look.stops.len() > 1)
                        || e.modifiers.alt,
                    snapped: None,
                    horizontal: part == Part::Grain
                        && grab.is_none()
                        && (pointer.1 - 0.5).abs() < 0.1,
                };
                if drag.horizontal {
                    let next = drag.sample(e.position);
                    change(next, false, window, cx);
                } else if grab.is_none() {
                    drag.preview(e.position, cx);
                }
                gesture.drag.update(cx, |active, _| *active = Some(drag));
                window.refresh();
            })
    }
}

pub(super) fn adjustable(
    control: Stateful<Div>,
    part: Part,
    editor: &ThemeEditor,
    unlinked: bool,
) -> Stateful<Div> {
    let before = editor.theme.clone();
    let value = part.value(&before.look);
    let host = editor.host.clone();
    let change = editor.on_change.clone();
    let select = editor.on_select.clone();
    let degrees = matches!(part, Part::Color(_) | Part::Direction);
    let scale = if degrees { 1. } else { 100. };
    let step =
        move |key: &str, fine: bool, independent: bool, window: &mut Window, cx: &mut App| {
            let amount = if fine { 0.25 } else { 1. };
            let mut next = before.clone();
            let sign = if matches!(key, "left" | "down") {
                -1.
            } else {
                1.
            };
            let v = match key {
                "home" => 0.,
                "end" if degrees => 359.,
                "end" => 1.,
                _ if degrees => (value + sign * 5. * amount).rem_euclid(360.),
                _ => (value + sign * 0.05 * amount).clamp(0., 1.),
            };
            if let Part::Color(i) = part {
                select(i, window, cx);
                let s = &before.look.stops[i];
                if matches!(key, "up" | "down") {
                    next.look = before.look.with_stop_lightness(
                        i,
                        (stop_lightness(s) + sign * 0.04 * amount).clamp(0., 1.),
                    );
                } else {
                    let r = (s.x - 0.5).hypot(s.y - 0.5).max(0.02);
                    let (sin, cos) = v.to_radians().sin_cos();
                    next.look = linked(
                        &before.look,
                        i,
                        (0.5 + cos * r, 0.5 + sin * r),
                        unlinked || independent,
                    );
                }
            } else {
                if part == Part::Intensity {
                    part.feedback(host.as_ref(), value, v);
                }
                part.set(&mut next.look, v);
            }
            change(next, true, window, cx);
        };
    let (inc, dec) = (step.clone(), step.clone());
    let ring = editor.p.form_accent;
    control
        .focusable()
        .tab_index(0)
        .aria_numeric_value(value * scale)
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(if degrees { 360. } else { 100. })
        .aria_numeric_value_step(5.)
        .aria_value(match part {
            Part::Color(i) => format!(
                "{}, {:.0} degrees",
                editor.theme.look.stops[i].color.to_rgba().to_hex_rgb(),
                value
            ),
            Part::Direction => format!("{value:.0}°"),
            _ => format!("{:.0}%", value * 100.),
        })
        .focus_visible(move |style| style.border(px(2.)).border_color(ring))
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let key = e.keystroke.key.as_str();
            let mods = e.keystroke.modifiers;
            if !mods.platform
                && !mods.control
                && matches!(key, "left" | "right" | "up" | "down" | "home" | "end")
            {
                cx.stop_propagation();
                step(key, mods.shift, mods.alt, window, cx);
            }
        })
        .on_a11y_action(AccessibleAction::Increment, move |_, w, c| {
            inc("right", false, false, w, c)
        })
        .on_a11y_action(AccessibleAction::Decrement, move |_, w, c| {
            dec("left", false, false, w, c)
        })
}
