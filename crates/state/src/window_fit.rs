const STEP: f64 = 28.0;
const MOST_STEPS: u8 = 64;
const ROUNDING: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn overlap(self, other: Rect) -> f64 {
        let w = (self.x + self.w).min(other.x + other.w) - self.x.max(other.x);
        let h = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }

    pub fn holds(self, inner: Rect) -> bool {
        inner.x >= self.x
            && inner.y >= self.y
            && inner.x + inner.w <= self.x + self.w
            && inner.y + inner.h <= self.y + self.h
    }

    pub fn usable(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.w > 0.0
            && self.h > 0.0
    }

    fn times(self, by: f64) -> Rect {
        Rect {
            x: self.x * by,
            y: self.y * by,
            w: self.w * by,
            h: self.h * by,
        }
    }

    fn covers_exactly(self, other: Rect) -> bool {
        (self.x - other.x).abs() <= ROUNDING
            && (self.y - other.y).abs() <= ROUNDING
            && (self.w - other.w).abs() <= ROUNDING
            && (self.h - other.h).abs() <= ROUNDING
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub bounds: Rect,
    pub visible: Rect,
    pub scale: Option<f64>,
}

fn centred(start: f64, extent: f64, side: f64) -> f64 {
    (start + (extent - side) / 2.0)
        .round()
        .clamp(start, (start + extent - side).max(start))
}

fn kept(origin: f64, start: f64, extent: f64, side: f64) -> f64 {
    origin.clamp(start, (start + extent - side).max(start))
}

pub fn on_screen(frame: Rect, screens: &[Rect], target: usize, visible: Rect) -> Rect {
    placed(
        frame,
        holds_most(frame, screens.iter().copied(), target),
        visible,
    )
}

fn holds_most(frame: Rect, screens: impl Iterator<Item = Rect> + Clone, target: usize) -> bool {
    let mine = screens
        .clone()
        .nth(target)
        .map_or(0.0, |screen| frame.overlap(screen));
    mine > 0.0
        && screens
            .enumerate()
            .all(|(index, screen)| index == target || frame.overlap(screen) <= mine)
}

fn placed(frame: Rect, keep: bool, visible: Rect) -> Rect {
    let w = frame.w.min(visible.w);
    let h = frame.h.min(visible.h);
    if keep {
        Rect {
            x: kept(frame.x, visible.x, visible.w, w),
            y: kept(frame.y, visible.y, visible.h, h),
            w,
            h,
        }
    } else {
        Rect {
            x: centred(visible.x, visible.w, w),
            y: centred(visible.y, visible.h, h),
            w,
            h,
        }
    }
}

fn display_for(
    frame: Rect,
    screens: impl Iterator<Item = Rect>,
    displays: &[Display],
    primary: Option<usize>,
) -> Option<usize> {
    let usable = |index: &usize| displays[*index].visible.usable();
    let mut best: Option<(usize, f64)> = None;
    for (index, screen) in screens.enumerate().filter(|(index, _)| usable(index)) {
        let overlap = frame.overlap(screen);
        if overlap > 0.0 && best.is_none_or(|(_, most)| overlap > most) {
            best = Some((index, overlap));
        }
    }
    best.map(|(index, _)| index)
        .or_else(|| {
            primary
                .filter(|index| *index < displays.len())
                .filter(usable)
        })
        .or_else(|| (0..displays.len()).find(usable))
}

pub fn fit_on_displays(
    frame: Rect,
    scale: Option<f64>,
    displays: &[Display],
    primary: Option<usize>,
) -> Option<(usize, Rect)> {
    fit_resized(frame, [frame.w, frame.h], scale, displays, primary)
}

pub fn fit_resized(
    frame: Rect,
    [w, h]: [f64; 2],
    scale: Option<f64>,
    displays: &[Display],
    primary: Option<usize>,
) -> Option<(usize, Rect)> {
    if !frame.usable() {
        return None;
    }
    let scale = scale.filter(|_| displays.iter().all(|display| display.scale.is_some()));
    let in_pixels = |rect: Rect, by: Option<f64>| by.map_or(rect, |by| rect.times(by));
    let asked = in_pixels(frame, scale);
    let screens = displays
        .iter()
        .map(|display| in_pixels(display.bounds, scale.and(display.scale)));
    let target = display_for(asked, screens.clone(), displays, primary)?;
    let keep = holds_most(asked, screens, target);
    let Display {
        visible,
        scale: now,
        ..
    } = displays[target];
    let by = scale.zip(now).map_or(1.0, |(was, now)| was / now);
    let (x, y) = (frame.x * by, frame.y * by);
    Some((target, placed(Rect { x, y, w, h }, keep, visible)))
}

pub fn under_pointer(
    from: Rect,
    was: f64,
    at: [f64; 2],
    grab: [f64; 2],
    displays: &[Display],
) -> Option<(Rect, f64)> {
    let [x, y] = [from.x + at[0], from.y + at[1]].map(|along| (along * was).round());
    let spans = |at: f64, start: f64, side: f64| at >= start.round() && at < (start + side).round();
    let (visible, now) = displays.iter().find_map(|display| {
        let by = display.scale.filter(|_| display.visible.usable())?;
        let screen = display.bounds.times(by);
        (spans(x, screen.x, screen.w) && spans(y, screen.y, screen.h))
            .then_some((display.visible, by))
    })?;
    let (x, y) = ((x / now - grab[0]).round(), (y / now - grab[1]).round());
    Some((placed(Rect { x, y, ..from }, true, visible), now))
}

pub fn shifted_from(source: Rect, shift: [f64; 2], visible: Rect) -> Rect {
    let along = |by: f64, end: f64, last: f64| by.min(last - end).max(0.0);
    let right = along(shift[0], source.x + source.w, visible.x + visible.w);
    let down = along(shift[1], source.y + source.h, visible.y + visible.h);
    Rect {
        x: source.x + right,
        y: source.y + down,
        ..source
    }
}

fn stops(at: f64, start: f64, last: f64) -> Vec<f64> {
    let steps = |from: f64| (0..MOST_STEPS).map(move |n| from + f64::from(n) * STEP);
    let onward = steps(at).take_while(|stop| *stop <= last);
    let wrapped = steps(start).take_while(|stop| *stop + STEP <= at);
    onward.chain(wrapped).collect()
}

pub fn beside(frame: Rect, open: &[Rect], visible: Rect) -> Rect {
    let free = |spot: Rect| !open.iter().any(|other| other.covers_exactly(spot));
    if free(frame) {
        return frame;
    }
    let xs = stops(frame.x, visible.x, visible.x + visible.w - frame.w);
    let ys = stops(frame.y, visible.y, visible.y + visible.h - frame.h);
    (0..xs.len())
        .flat_map(|across| (0..ys.len()).map(move |down| (across + down, down)))
        .map(|(across, down)| Rect {
            x: xs[across % xs.len()],
            y: ys[down],
            ..frame
        })
        .find(|spot| visible.holds(*spot) && free(*spot))
        .unwrap_or(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn display(bounds: Rect, menu: f64) -> Display {
        Display {
            bounds,
            visible: rect(bounds.x, bounds.y + menu, bounds.w, bounds.h - menu),
            scale: None,
        }
    }

    #[test]
    fn a_window_saved_on_a_monitor_that_is_gone_opens_centred_on_the_primary() {
        let laptop = display(rect(0.0, 0.0, 1512.0, 982.0), 33.0);
        let saved = rect(2000.0, 200.0, 1200.0, 800.0);
        assert_eq!(
            fit_on_displays(saved, None, &[laptop], Some(0)),
            Some((0, rect(156.0, 108.0, 1200.0, 800.0)))
        );
    }

    #[test]
    fn a_window_mostly_on_the_second_monitor_stays_there_inside_its_visible_area() {
        let left = display(rect(0.0, 0.0, 1512.0, 982.0), 33.0);
        let right = display(rect(1512.0, 0.0, 2560.0, 1440.0), 25.0);
        let saved = rect(1400.0, 900.0, 1200.0, 800.0);
        assert_eq!(
            fit_on_displays(saved, None, &[left, right], Some(0)),
            Some((1, rect(1512.0, 640.0, 1200.0, 800.0)))
        );
    }

    #[test]
    fn a_window_larger_than_every_monitor_shrinks_to_the_visible_area() {
        let only = display(rect(0.0, 0.0, 800.0, 600.0), 40.0);
        let saved = rect(-50.0, -50.0, 4000.0, 3000.0);
        assert_eq!(
            fit_on_displays(saved, None, &[only], None),
            Some((0, rect(0.0, 40.0, 800.0, 560.0)))
        );
    }

    #[test]
    fn displays_with_no_usable_area_are_never_chosen() {
        let broken = Display {
            bounds: rect(0.0, 0.0, 800.0, 600.0),
            visible: rect(0.0, 0.0, f64::NAN, 600.0),
            scale: None,
        };
        let good = display(rect(800.0, 0.0, 800.0, 600.0), 0.0);
        assert_eq!(
            fit_on_displays(
                rect(10.0, 10.0, 300.0, 200.0),
                None,
                &[broken, good],
                Some(0)
            )
            .map(|f| f.0),
            Some(1)
        );
        assert_eq!(
            fit_on_displays(rect(10.0, 10.0, 300.0, 200.0), None, &[broken], Some(0)),
            None
        );
        assert_eq!(
            fit_on_displays(rect(f64::NAN, 10.0, 300.0, 200.0), None, &[good], Some(0)),
            None
        );
        assert_eq!(
            fit_on_displays(rect(0.0, 0.0, 1.0, 1.0), None, &[], Some(0)),
            None
        );
    }

    #[test]
    fn a_fractional_screen_never_lets_a_centred_window_spill_out() {
        let visible = rect(0.1, 0.1, 0.7, 0.7);
        let gone = rect(50.0, 50.0, 5.0, 5.0);
        let placed = on_screen(gone, &[visible], 0, visible);
        assert!(visible.holds(placed), "{placed:?}");
    }

    #[test]
    fn every_saved_frame_on_every_monitor_layout_lands_inside_a_connected_visible_area() {
        let steps = [-3.0, -1.0, 0.0, 1.0, 2.0, 4.0, 7.0];
        let sizes = [1.0, 2.0, 3.0, 5.0, 9.0];
        let layouts: Vec<Vec<Display>> = vec![
            vec![display(rect(0.0, 0.0, 6.0, 5.0), 1.0)],
            vec![
                display(rect(0.0, 0.0, 6.0, 5.0), 1.0),
                display(rect(6.0, 0.0, 4.0, 7.0), 0.0),
            ],
            vec![
                display(rect(0.0, 0.0, 6.0, 5.0), 0.0),
                display(rect(-5.0, -2.0, 5.0, 3.0), 1.0),
            ],
        ];
        let mut checked = 0usize;
        for layout in &layouts {
            for connected in 1..=layout.len() {
                let displays = &layout[..connected];
                for primary in [None, Some(0), Some(connected)] {
                    for x in steps {
                        for y in steps {
                            for w in sizes {
                                for h in sizes {
                                    let saved = rect(x, y, w, h);
                                    let (index, placed) =
                                        fit_on_displays(saved, None, displays, primary)
                                            .expect("a connected display");
                                    let visible = displays[index].visible;
                                    assert!(visible.holds(placed), "{saved:?} -> {placed:?}");
                                    assert_eq!(placed.w, w.min(visible.w));
                                    assert_eq!(placed.h, h.min(visible.h));
                                    let fully_inside = visible.holds(saved);
                                    if fully_inside {
                                        assert_eq!(placed, saved);
                                    }
                                    checked += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000);
    }

    #[derive(Clone, Copy, Debug)]
    struct Monitor {
        area: Rect,
        scale: f32,
    }

    impl Monitor {
        fn listed(self) -> Display {
            let shown = |pixels: f64| f64::from(pixels as f32 / self.scale);
            let Rect { x, y, w, h } = self.area;
            Display {
                bounds: rect(shown(x), shown(y), shown(w), shown(h)),
                visible: rect(shown(x), shown(y), shown(w), shown(h - 48.0)),
                scale: Some(self.scale.into()),
            }
        }

        fn beside(self, main: Rect, side: usize) -> Monitor {
            let Rect { w, h, .. } = self.area;
            let (x, y) = match side {
                0 => (main.x + main.w, main.y),
                1 => (main.x - w, main.y),
                2 => (main.x, main.y - h),
                _ => (main.x, main.y + main.h),
            };
            let area = rect(x, y, w, h);
            Monitor { area, ..self }
        }
    }

    fn monitors() -> Vec<Monitor> {
        let sizes = [(1920.0, 1080.0), (3840.0, 2160.0)];
        sizes
            .into_iter()
            .flat_map(|(w, h)| {
                [1.0, 1.25, 1.5, 2.0].map(|scale| Monitor {
                    area: rect(0.0, 0.0, w, h),
                    scale,
                })
            })
            .collect()
    }

    fn arrangements() -> Vec<Vec<Monitor>> {
        let kinds = monitors();
        let mut found = Vec::new();
        for &main in &kinds {
            for &second in &kinds {
                for side in 0..4 {
                    let second = second.beside(main.area, side);
                    found.push(vec![main, second]);
                    for &third in &kinds {
                        for side in 0..4 {
                            let third = third.beside(second.area, side);
                            if third.area.overlap(main.area) == 0.0 {
                                found.push(vec![main, second, third]);
                            }
                        }
                    }
                }
            }
        }
        found
    }

    fn orders(count: usize) -> &'static [&'static [usize]] {
        if count == 2 {
            &[&[0, 1], &[1, 0]]
        } else {
            &[
                &[0, 1, 2],
                &[0, 2, 1],
                &[1, 0, 2],
                &[1, 2, 0],
                &[2, 0, 1],
                &[2, 1, 0],
            ]
        }
    }

    fn windows_on(monitor: Monitor) -> [Rect; 4] {
        let Rect { x, y, w, h } = monitor.listed().visible;
        let (right, bottom) = (x + w - 800.0, y + h - 450.0);
        [
            rect(x, y, 800.0, 450.0),
            rect(right, bottom, 800.0, 450.0),
            rect((x + right) / 2.0, (y + bottom) / 2.0, 800.0, 450.0),
            rect(x - 8.0, y - 8.0, w + 16.0, h + 16.0),
        ]
    }

    fn close(one: Rect, other: Rect) -> bool {
        let apart = [
            one.x - other.x,
            one.y - other.y,
            one.w - other.w,
            one.h - other.h,
        ];
        apart.iter().all(|by| by.abs() < 0.01)
    }

    fn inside(area: Rect, placed: Rect) -> bool {
        rect(area.x - 0.01, area.y - 0.01, area.w + 0.02, area.h + 0.02).holds(placed)
    }

    #[test]
    fn a_window_reopens_on_its_monitor_in_every_arrangement_scaling_and_list_order() {
        let mut checked = 0usize;
        for layout in arrangements() {
            for order in orders(layout.len()) {
                let displays: Vec<Display> = order.iter().map(|at| layout[*at].listed()).collect();
                let primary = order.iter().position(|at| *at == 0);
                for (home, at) in order.iter().enumerate() {
                    let monitor = layout[*at];
                    for saved in windows_on(monitor) {
                        let scale = Some(f64::from(monitor.scale));
                        let what = || format!("{saved:?} at {scale:?} on {layout:?} as {order:?}");
                        let visible = displays[home].visible;
                        let (index, placed) =
                            fit_on_displays(saved, scale, &displays, primary).expect("a display");
                        assert_eq!(index, home, "{}", what());
                        assert!(inside(visible, placed), "{placed:?} {}", what());
                        let size = (saved.w.min(visible.w), saved.h.min(visible.h));
                        assert_eq!((placed.w, placed.h), size, "{}", what());
                        let fits = saved.w == 800.0;
                        assert!(!fits || close(placed, saved), "{}", what());

                        let (index, placed) =
                            fit_on_displays(saved, None, &displays, primary).expect("a display");
                        assert!(inside(displays[index].visible, placed), "older {}", what());

                        let mut left = displays.clone();
                        left.remove(home);
                        let primary = primary.filter(|main| *main != home);
                        let primary = primary.map(|main| main - usize::from(main > home));
                        let (index, placed) =
                            fit_on_displays(saved, scale, &left, primary).expect("a display");
                        assert!(inside(left[index].visible, placed), "gone {}", what());
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 100_000, "{checked}");
    }

    #[test]
    fn a_dropped_tab_opens_under_the_pointer_in_every_arrangement() {
        let grab = [90.0, 70.0];
        let [mut checked, mut moved] = [0usize; 2];
        for layout in arrangements() {
            let displays: Vec<Display> = layout.iter().map(|monitor| monitor.listed()).collect();
            for (source, home) in layout.iter().zip(&displays) {
                let from = rect(home.visible.x + 90.0, home.visible.y + 50.0, 800.0, 450.0);
                let was = f64::from(source.scale);
                for (target, monitor) in layout.iter().enumerate() {
                    let Rect { x, y, w, h } = monitor.area;
                    let visible = displays[target].visible;
                    for (across, down) in [0.0, 0.05, 0.3, 0.6, 0.95]
                        .into_iter()
                        .flat_map(|across| [0.0, 0.1, 0.5, 0.9].map(|down| (across, down)))
                    {
                        let pointer = [(x + w * across).round(), (y + h * down).round()];
                        let at = [pointer[0] / was - from.x, pointer[1] / was - from.y];
                        let what = || format!("{pointer:?} from {source:?} on {layout:?}");
                        let (opened, now) =
                            under_pointer(from, was, at, grab, &displays).expect("a display");
                        assert_eq!(now, f64::from(monitor.scale), "{}", what());
                        assert!(inside(visible, opened), "{opened:?} {}", what());
                        let (index, placed) =
                            fit_on_displays(opened, Some(now), &displays, Some(0)).expect("one");
                        assert_eq!(index, target, "{}", what());
                        assert!(close(placed, opened), "{placed:?} {}", what());
                        let wanted = [0, 1].map(|axis| pointer[axis] / now - grab[axis]);
                        let wanted = rect(wanted[0], wanted[1], from.w, from.h);
                        if visible.holds(wanted) {
                            let off = [opened.x - wanted.x, opened.y - wanted.y];
                            assert!(off.iter().all(|by| by.abs() <= 0.5), "{off:?} {}", what());
                        } else {
                            moved += 1;
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 100_000 && moved > 0, "{checked} {moved}");
    }

    #[test]
    fn a_tab_dropped_near_an_edge_stays_on_the_monitor_under_the_pointer() {
        let [main, left] = [(0.0, 1920.0, 1.0), (-3840.0, 3840.0, 2.0)].map(|(x, w, scale)| {
            let area = rect(x, 0.0, w, w * 9.0 / 16.0);
            Monitor { area, scale }.listed()
        });
        let from = rect(100.0, 100.0, 800.0, 450.0);
        for displays in [[main, left], [left, main]] {
            let (opened, now) =
                under_pointer(from, 1.0, [-540.0, 150.0], [90.0, 70.0], &displays).expect("one");
            assert_eq!((opened, now), (rect(-800.0, 55.0, 800.0, 450.0), 2.0));
            let again = fit_on_displays(opened, Some(now), &displays, Some(0));
            assert_eq!(again.map(|(index, _)| displays[index]), Some(left));
        }
    }

    #[test]
    fn a_tab_dropped_off_every_monitor_or_without_a_scaling_has_no_place_under_the_pointer() {
        let screen = Monitor {
            area: rect(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        };
        let from = rect(0.0, 0.0, 800.0, 450.0);
        let place = |at, display| under_pointer(from, 1.0, at, [90.0, 70.0], &[display]);
        let listed = screen.listed();
        let unscaled = Display {
            scale: None,
            ..listed
        };
        let covered = Display {
            visible: rect(0.0, 0.0, f64::NAN, 0.0),
            ..listed
        };
        let held = Some((rect(10.0, 30.0, 800.0, 450.0), 1.0));
        assert_eq!(place([100.0, 100.0], listed), held);
        assert_eq!(place([1920.0, 100.0], listed), None);
        assert_eq!(place([100.0, 100.0], unscaled), None);
        assert_eq!(place([100.0, 100.0], covered), None);
    }

    #[test]
    fn a_window_with_a_new_size_stays_on_its_monitor_in_every_arrangement() {
        let mut checked = 0usize;
        for layout in arrangements() {
            let displays: Vec<Display> = layout.iter().map(|monitor| monitor.listed()).collect();
            for (home, monitor) in layout.iter().enumerate() {
                let visible = displays[home].visible;
                let scale = Some(f64::from(monitor.scale));
                for saved in windows_on(*monitor) {
                    for size in [[320.0, 300.0], [960.0, 900.0], [1280.0, 1200.0]] {
                        let (index, placed) =
                            fit_resized(saved, size, scale, &displays, Some(0)).expect("a display");
                        let what = || format!("{saved:?} now {size:?} on {layout:?}");
                        assert_eq!(index, home, "{}", what());
                        assert!(inside(visible, placed), "{placed:?} {}", what());
                        let fitted = [size[0].min(visible.w), size[1].min(visible.h)];
                        assert_eq!([placed.w, placed.h], fitted, "{}", what());
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 100_000, "{checked}");
    }

    #[test]
    fn a_window_stays_on_a_monitor_whose_scaling_changed_since() {
        let [main, second] = [(0.0, 1920.0), (1920.0, 3840.0)].map(|(x, w)| Monitor {
            area: rect(x, 0.0, w, w * 9.0 / 16.0),
            scale: 1.0,
        });
        let saved = rect(1920.0 / 2.0 + 300.0, 200.0, 800.0, 450.0);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let second = Monitor { scale, ..second };
            let displays = [main.listed(), second.listed()];
            let (index, placed) =
                fit_on_displays(saved, Some(2.0), &displays, Some(0)).expect("a display");
            assert_eq!(index, 1, "{scale}");
            let scale = f64::from(scale);
            let expected = rect(2520.0 / scale, 400.0 / scale, 800.0, 450.0);
            assert!(close(placed, expected), "{placed:?}");
        }
    }

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1040.0,
    };

    fn moved(frame: Rect, x: f64, y: f64) -> Rect {
        rect(frame.x + x, frame.y + y, frame.w, frame.h)
    }

    #[test]
    fn a_window_exactly_on_another_one_opens_further_down_and_to_the_right() {
        let open = rect(320.0, 110.0, 1280.0, 820.0);
        assert_eq!(beside(open, &[open], SCREEN), moved(open, STEP, STEP));
        for rounded in [moved(open, 1.0, -1.0), rect(319.4, 110.6, 1281.3, 818.7)] {
            assert_eq!(beside(open, &[rounded], SCREEN), moved(open, STEP, STEP));
        }
        for scale in [1.25, 1.5, 1.75, 2.0, 3.0] {
            let pixels = |v: f64| (v * scale).round() / scale;
            let wanted = rect(33.3, 47.7, 1101.1, 703.9);
            let live = rect(
                pixels(wanted.x),
                pixels(wanted.y),
                pixels(wanted.w),
                pixels(wanted.h),
            );
            assert_eq!(beside(wanted, &[live], SCREEN), moved(wanted, STEP, STEP));
        }
    }

    #[test]
    fn a_new_window_keeps_the_size_and_shifts_only_as_far_as_there_is_room() {
        let monitor = rect(1920.0, 31.0, 1920.0, 1049.0);
        let shift = [29.0, 29.0];
        let from = |source: Rect| shifted_from(source, shift, monitor);
        let small = rect(1980.0, 71.0, 560.0, 460.0);
        assert_eq!(from(small), moved(small, 29.0, 29.0));
        assert_eq!(from(monitor), monitor);
        let nearly = rect(1920.0, 31.0, 1920.0, 1040.0);
        assert_eq!(from(nearly), moved(nearly, 0.0, 9.0));
        let tall = rect(2020.0, 31.0, 640.0, 1049.0);
        assert_eq!(from(tall), moved(tall, 29.0, 0.0));
        let behind_the_dock = rect(1920.0, 31.0, 1920.0, 1052.0);
        assert_eq!(from(behind_the_dock), behind_the_dock);
        let hanging_over = rect(3600.0, 900.0, 900.0, 700.0);
        assert_eq!(from(hanging_over), hanging_over);
        let wrapped = shifted_from(small, [-1000.0, 29.0], monitor);
        assert_eq!(wrapped, moved(small, 0.0, 29.0));
    }

    #[test]
    fn a_window_that_only_overlaps_another_one_stays() {
        let wanted = rect(320.0, 110.0, 1280.0, 820.0);
        assert_eq!(beside(wanted, &[], SCREEN), wanted);
        for other in [
            moved(wanted, 3.0, 0.0),
            moved(wanted, 0.0, -3.0),
            rect(320.0, 110.0, 1280.0, 700.0),
            rect(320.0, 110.0, 900.0, 820.0),
            SCREEN,
        ] {
            assert_eq!(beside(wanted, &[other], SCREEN), wanted, "{other:?}");
        }
    }

    #[test]
    fn every_window_opened_at_one_place_gets_a_free_spot_until_the_screen_is_full() {
        let screens = [
            (SCREEN, rect(320.0, 110.0, 1280.0, 820.0)),
            (
                rect(0.0, 0.0, 1440.0, 852.0),
                rect(80.0, 16.0, 1280.0, 820.0),
            ),
            (
                rect(-2560.0, -300.0, 2560.0, 1400.0),
                rect(-1900.0, 0.0, 1200.0, 800.0),
            ),
            (
                rect(0.0, 0.0, 1300.0, 820.0),
                rect(10.0, 0.0, 1280.0, 820.0),
            ),
        ];
        for (screen, wanted) in screens {
            let mut open = vec![wanted];
            loop {
                let spot = beside(wanted, &open, screen);
                if spot == wanted {
                    break;
                }
                assert!(screen.holds(spot), "{spot:?} leaves {screen:?}");
                assert_eq!((spot.w, spot.h), (wanted.w, wanted.h));
                for other in &open {
                    let apart = (spot.x - other.x).abs().max((spot.y - other.y).abs());
                    assert!(apart >= STEP, "{spot:?} lies on {other:?}");
                }
                open.push(spot);
            }
            let across = stops(wanted.x, screen.x, screen.x + screen.w - wanted.w);
            let down = stops(wanted.y, screen.y, screen.y + screen.h - wanted.h);
            assert_eq!(open.len(), across.len() * down.len(), "{screen:?}");
        }
    }

    #[test]
    fn six_windows_fill_three_places_across_and_two_down_and_a_seventh_stays() {
        let screen = rect(0.0, 0.0, 1340.0, 850.0);
        let wanted = rect(0.0, 0.0, 1280.0, 820.0);
        let mut open: Vec<Rect> = Vec::new();
        for _ in 0..6 {
            open.push(beside(wanted, &open, screen));
        }
        let places: Vec<_> = open.iter().map(|spot| (spot.x, spot.y)).collect();
        assert_eq!(
            places,
            [
                (0.0, 0.0),
                (28.0, 28.0),
                (28.0, 0.0),
                (56.0, 28.0),
                (56.0, 0.0),
                (0.0, 28.0)
            ]
        );
        assert_eq!(beside(wanted, &open, screen), wanted);
        open.remove(4);
        assert_eq!(beside(wanted, &open, screen), moved(wanted, 56.0, 0.0));
    }

    #[test]
    fn a_window_at_the_edge_wraps_around_and_one_without_room_stays() {
        let corner = rect(640.0, 220.0, 1280.0, 820.0);
        assert_eq!(
            beside(corner, &[corner], SCREEN),
            rect(0.0, 0.0, 1280.0, 820.0)
        );
        assert_eq!(beside(SCREEN, &[SCREEN], SCREEN), SCREEN);
        let larger = rect(-10.0, -10.0, 3000.0, 2000.0);
        assert_eq!(beside(larger, &[larger], SCREEN), larger);
    }

    #[test]
    fn a_window_hanging_over_the_edge_steps_back_inside_the_screen() {
        for hanging in [
            rect(-400.0, 100.0, 1000.0, 700.0),
            rect(1500.0, 100.0, 1000.0, 700.0),
            rect(300.0, 900.0, 1000.0, 700.0),
        ] {
            assert_eq!(beside(hanging, &[], SCREEN), hanging);
            let spot = beside(hanging, &[hanging], SCREEN);
            assert!(SCREEN.holds(spot), "{hanging:?} -> {spot:?}");
        }
    }

    #[test]
    fn closing_and_reopening_a_window_never_makes_it_creep() {
        let other = rect(320.0, 110.0, 1280.0, 820.0);
        let first = beside(other, &[other], SCREEN);
        let mut place = first;
        for round in 0..10 {
            let open = if round % 2 == 0 { vec![other] } else { vec![] };
            place = beside(place, &open, SCREEN);
            assert_eq!(place, first, "round {round}");
        }
    }
}
