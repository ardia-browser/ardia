#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GestureAction {
    pub command: &'static str,
    pub title: &'static str,
    pub symbol: &'static str,
    pub telemetry: &'static str,
    pub field: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

pub const REVEAL_RADIUS: f64 = 12.0;
pub const CENTER_FRACTION: f64 = 0.58;
pub const SLICE_ANGLE: f64 = std::f64::consts::TAU / ACTIONS.len() as f64;

pub const ACTIONS: [GestureAction; 8] = [
    GestureAction {
        command: "forward",
        title: "Forward",
        symbol: "arrow.right",
        telemetry: "forward",
        field: "mouse_gesture_runs_forward",
    },
    GestureAction {
        command: "nextTab",
        title: "Next Tab",
        symbol: "chevron.right.2",
        telemetry: "next_tab",
        field: "mouse_gesture_runs_next_tab",
    },
    GestureAction {
        command: "newTab",
        title: "New Tab",
        symbol: "plus",
        telemetry: "new_tab",
        field: "mouse_gesture_runs_new_tab",
    },
    GestureAction {
        command: "previousTab",
        title: "Previous Tab",
        symbol: "chevron.left.2",
        telemetry: "previous_tab",
        field: "mouse_gesture_runs_previous_tab",
    },
    GestureAction {
        command: "back",
        title: "Back",
        symbol: "arrow.left",
        telemetry: "back",
        field: "mouse_gesture_runs_back",
    },
    GestureAction {
        command: "reopenClosedTab",
        title: "Reopen Tab",
        symbol: "arrow.uturn.backward",
        telemetry: "reopen_closed_tab",
        field: "mouse_gesture_runs_reopen_closed_tab",
    },
    GestureAction {
        command: "closeTab",
        title: "Close Tab",
        symbol: "xmark",
        telemetry: "close_tab",
        field: "mouse_gesture_runs_close_tab",
    },
    GestureAction {
        command: "reload",
        title: "Reload",
        symbol: "arrow.clockwise",
        telemetry: "reload",
        field: "mouse_gesture_runs_reload",
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialMenu {
    pub center: Point,
    pub radius: f64,
    pub little: bool,
    pub visible: bool,
    pub selected: Option<usize>,
}

impl RadialMenu {
    pub fn new(center: Point, radius: f64, little: bool) -> Self {
        Self {
            center,
            radius,
            little,
            visible: false,
            selected: None,
        }
    }

    pub fn available(&self, index: usize) -> bool {
        !self.little || super::allowed_in_little(ACTIONS[index].command)
    }

    pub fn action(&self) -> Option<GestureAction> {
        self.selected.map(|index| ACTIONS[index])
    }

    pub fn update(&mut self, point: Point) -> bool {
        let dx = point.x - self.center.x;
        let dy = point.y - self.center.y;
        let distance = dx.hypot(dy);
        if !distance.is_finite() {
            return false;
        }
        let before = *self;
        self.visible |= distance >= REVEAL_RADIUS;
        self.selected = if distance >= self.radius * CENTER_FRACTION {
            let sector = (dy.atan2(dx) / SLICE_ANGLE).round() as isize;
            let index = sector.rem_euclid(ACTIONS.len() as isize) as usize;
            self.available(index).then_some(index)
        } else {
            None
        };
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_the_menu_moves_the_slices_but_preserves_click_slop() {
        for (radius, threshold) in [(64.0, 37.12), (100.0, 58.0), (160.0, 92.8)] {
            let mut menu = RadialMenu::new(Point::default(), radius, false);
            assert!(!menu.update(Point::new(11.9, 0.0)));
            assert!(menu.update(Point::new(12.0, 0.0)));
            assert!(!menu.update(Point::new(threshold - 0.1, 0.0)));
            assert!(menu.action().is_none());
            assert!(menu.update(Point::new(threshold + 0.1, 0.0)));
            assert_eq!(menu.action().unwrap().command, "forward");
            assert!(menu.update(Point::new(threshold - 0.1, 0.0)));
            assert!(menu.visible && menu.action().is_none());
        }
    }

    #[test]
    fn diagonal_distances_use_the_same_radii_as_the_axes() {
        let mut menu = RadialMenu::new(Point::default(), 100.0, false);
        assert!(!menu.update(Point::new(8.0, 8.0)));
        assert!(menu.update(Point::new(9.0, 9.0)));
        assert!(menu.visible);
        assert!(!menu.update(Point::new(41.0, -41.0)));
        assert_eq!(menu.action(), None);
        assert!(menu.update(Point::new(42.0, -42.0)));
        assert_eq!(menu.action().unwrap().command, "reload");
    }

    #[test]
    fn every_slice_covers_45_degrees_including_across_the_negative_x_axis() {
        let mut menu = RadialMenu::new(Point::default(), 100.0, false);
        for index in 0..ACTIONS.len() {
            for offset in [-22.49_f64, 0.0, 22.49] {
                let angle = SLICE_ANGLE * index as f64 + offset.to_radians();
                menu.update(Point::new(angle.cos() * 75.0, angle.sin() * 75.0));
                assert_eq!(menu.selected, Some(index));
            }
        }
    }

    #[test]
    fn every_action_has_a_real_command_and_distinct_symbol_and_counter() {
        let mut symbols = std::collections::HashSet::new();
        let mut counters = std::collections::HashSet::new();
        for action in ACTIONS {
            assert!(ardia_state::commands::Command::parse_id(action.command).is_some());
            assert!(symbols.insert(action.symbol));
            assert!(counters.insert(action.field));
            assert_eq!(
                action.field,
                format!("mouse_gesture_runs_{}", action.telemetry)
            );
        }
    }
}
