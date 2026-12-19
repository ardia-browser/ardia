use crate::swipe_pager::RELEASE_VELOCITY;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeadingView {
    pub at_leading: bool,
    pub home: i32,
    pub floor: i32,
    pub page_position: f32,
    pub lead: f32,
}

pub fn leading_view(
    anchor: Option<usize>,
    selected: i32,
    position: f32,
    leading: bool,
) -> LeadingView {
    let Some(anchor) = anchor.map(page) else {
        return LeadingView {
            at_leading: false,
            home: selected,
            floor: 0,
            page_position: position,
            lead: 0.0,
        };
    };
    let at_leading = selected == anchor - 1;
    LeadingView {
        at_leading,
        home: if at_leading { anchor } else { selected },
        floor: if leading { anchor - 1 } else { anchor },
        page_position: position.max(anchor as f32),
        lead: (anchor as f32 - position).max(0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepAction {
    Stay,
    Lead,
    Switch(usize),
}

pub fn step_action(
    anchor: Option<usize>,
    selected: i32,
    leading: bool,
    count: usize,
    delta: i32,
    wrap: bool,
) -> StepAction {
    let count = page(count.max(1));
    let view = leading_view(anchor, selected, 0.0, leading);
    if wrap {
        let index = (view.home + delta).rem_euclid(count);
        return if index == view.home {
            StepAction::Stay
        } else {
            StepAction::Switch(index as usize)
        };
    }
    let floor = if leading && anchor.is_none() && selected == 0 {
        -1
    } else {
        view.floor
    };
    let target = (selected + delta).max(floor).min(count - 1);
    if target == selected {
        StepAction::Stay
    } else if target < 0 || anchor.is_some_and(|anchor| target == page(anchor) - 1) {
        StepAction::Lead
    } else {
        StepAction::Switch(target as usize)
    }
}

pub fn drag_bounds_from(home: i32, position: f32, floor: i32, count: usize) -> (i32, i32) {
    let last = page(count.max(1)) - 1;
    let lo = floor.max((home - 1).min(position.floor() as i32));
    let hi = last.min((home + 1).max(position.ceil() as i32));
    (lo, hi.max(lo))
}

pub fn release_target_from(
    position: f32,
    velocity: f32,
    home: i32,
    floor: i32,
    count: usize,
) -> i32 {
    let last = page(count.max(1)) - 1;
    let home = home.min(last);
    let aimed = if velocity.abs() >= RELEASE_VELOCITY {
        if velocity > 0.0 {
            position.floor() as i32 + 1
        } else {
            position.ceil() as i32 - 1
        }
    } else {
        position.round() as i32
    };
    floor.max(home - 1).max(last.min(home + 1).min(aimed))
}

pub fn towards(target: f32, position: f32, velocity: f32) -> f32 {
    let distance = target - position;
    if distance != 0.0 && velocity != 0.0 && (distance > 0.0) == (velocity > 0.0) {
        velocity
    } else {
        0.0
    }
}

fn page(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_an_anchor_the_view_is_the_plain_profile_pager() {
        let view = leading_view(None, 2, 1.6, true);
        assert_eq!(
            view,
            LeadingView {
                at_leading: false,
                home: 2,
                floor: 0,
                page_position: 1.6,
                lead: 0.0
            }
        );
    }

    #[test]
    fn the_profile_pages_never_move_into_the_library_slot() {
        let view = leading_view(Some(1), 0, 0.25, true);
        assert!(view.at_leading);
        assert_eq!(view.home, 1);
        assert_eq!(view.floor, 0);
        assert_eq!(view.page_position, 1.0);
        assert!((view.lead - 0.75).abs() < 1e-6);
        let banded = leading_view(Some(0), -1, -1.2, true);
        assert!(
            (banded.lead - 1.2).abs() < 1e-6,
            "rubber-banding leads past 1"
        );
        assert_eq!(banded.page_position, 0.0);
    }

    #[test]
    fn turning_leading_off_lifts_the_floor_to_the_anchor() {
        assert_eq!(leading_view(Some(2), 1, 1.0, false).floor, 2);
    }

    #[test]
    fn stepping_back_from_the_first_profile_leads_only_with_a_leading_page() {
        assert_eq!(step_action(None, 0, true, 3, -1, false), StepAction::Lead);
        assert_eq!(step_action(None, 0, false, 3, -1, false), StepAction::Stay);
        assert_eq!(
            step_action(None, 2, true, 3, -1, false),
            StepAction::Switch(1)
        );
        assert_eq!(
            step_action(Some(0), -1, true, 3, -1, false),
            StepAction::Stay
        );
        assert_eq!(
            step_action(Some(0), -1, true, 3, 1, false),
            StepAction::Switch(0)
        );
        assert_eq!(
            step_action(Some(2), 2, true, 3, -1, false),
            StepAction::Lead
        );
    }

    #[test]
    fn wrapping_steps_ignore_the_library() {
        assert_eq!(
            step_action(None, 0, true, 3, -1, true),
            StepAction::Switch(2)
        );
        assert_eq!(
            step_action(Some(1), 0, true, 3, 1, true),
            StepAction::Switch(2)
        );
        assert_eq!(step_action(None, 0, true, 1, 1, true), StepAction::Stay);
    }

    #[test]
    fn with_a_floor_of_zero_the_bounds_and_release_match_the_profile_pager() {
        for pages in 1..5usize {
            for home in 0..pages {
                for tenth in -15..(pages as i32 * 10 + 15) {
                    let position = tenth as f32 / 10.0;
                    let (lo, hi) = crate::sidebar::pager::drag_bounds(home, position, pages);
                    assert_eq!(
                        drag_bounds_from(home as i32, position, 0, pages),
                        (lo as i32, hi as i32),
                        "{home} {position} {pages}"
                    );
                    for velocity in [-100.0, -4.0, 0.0, 4.0, 100.0] {
                        assert_eq!(
                            release_target_from(position, velocity, home as i32, 0, pages),
                            crate::sidebar::pager::release_target(position, velocity, home, pages)
                                as i32,
                            "{home} {position} {velocity} {pages}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_swipe_back_from_the_first_profile_reaches_the_library_and_no_further() {
        assert_eq!(drag_bounds_from(0, 0.0, -1, 3), (-1, 1));
        assert_eq!(release_target_from(-0.7, 0.0, 0, -1, 3), -1);
        assert_eq!(release_target_from(-1.6, -100.0, 0, -1, 3), -1);
        assert_eq!(drag_bounds_from(-1, -1.0, -1, 3), (-1, 0));
        assert_eq!(release_target_from(-0.2, 100.0, -1, -1, 3), 0);
        assert_eq!(
            release_target_from(0.8, 100.0, -1, -1, 3),
            0,
            "forward from the Library lands on the anchor, never past it"
        );
    }

    #[test]
    fn a_single_profile_still_has_room_for_the_library() {
        assert_eq!(drag_bounds_from(0, 0.0, -1, 1), (-1, 0));
        assert_eq!(release_target_from(-0.6, 0.0, 0, -1, 1), -1);
    }

    #[test]
    fn velocity_carries_only_toward_the_target() {
        assert_eq!(towards(1.0, 0.0, 2.0), 2.0);
        assert_eq!(towards(1.0, 0.0, -2.0), 0.0);
        assert_eq!(towards(0.0, 0.0, 2.0), 0.0);
    }
}

#[cfg(test)]
mod fixture {
    use super::*;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../tests/fixtures/pager-transitions.json");
    const FRAME: f64 = 1.0 / 120.0;
    const REST_DISPLACEMENT: f32 = 0.003;
    const REST_SPEED: f32 = 0.1;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Phase {
        Idle,
        Tracking,
        Settling,
    }

    impl Phase {
        fn name(self) -> &'static str {
            match self {
                Phase::Idle => "idle",
                Phase::Tracking => "tracking",
                Phase::Settling => "settling",
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    struct Spring {
        from: f32,
        target: f32,
        velocity: f32,
        start: f64,
    }

    #[derive(Clone, Debug, PartialEq)]
    struct StateEvent {
        phase: &'static str,
        selected: i32,
        leading: bool,
        profile: Option<String>,
    }

    #[derive(Default)]
    struct Clock {
        time: f64,
        reduced: bool,
        motions: usize,
        frame_due: bool,
    }

    #[derive(Clone, Copy, Debug, Default)]
    struct Props {
        selected: i32,
        ack: u64,
        library: bool,
    }

    struct Machine {
        clock: Clock,
        configured: bool,
        leading: bool,
        anchor: Option<usize>,
        count: usize,
        order: Option<Vec<String>>,
        selected: i32,
        position: f32,
        velocity: f32,
        phase: Phase,
        sequence: u64,
        counter: u64,
        selection_sequence: u64,
        props: Props,
        spring: Option<Spring>,
        lead_on_rest: bool,
        states: Vec<StateEvent>,
        positions: Vec<(f32, f32)>,
    }

    impl Machine {
        fn new() -> Self {
            Machine {
                clock: Clock::default(),
                configured: false,
                leading: false,
                anchor: None,
                count: 1,
                order: None,
                selected: 0,
                position: 0.0,
                velocity: 0.0,
                phase: Phase::Idle,
                sequence: 0,
                counter: 0,
                selection_sequence: 0,
                props: Props::default(),
                spring: None,
                lead_on_rest: false,
                states: Vec::new(),
                positions: Vec::new(),
            }
        }

        fn view(&self) -> LeadingView {
            leading_view(self.anchor, self.selected, self.position, self.leading)
        }

        fn next_sequence(&mut self) -> u64 {
            self.counter += 1;
            self.counter
        }

        fn clamp_index(index: i32, count: usize) -> i32 {
            index.clamp(0, page(count) - 1)
        }

        fn configure(
            &mut self,
            selected: i32,
            count: usize,
            ack: u64,
            order: Option<Vec<String>>,
            leading: bool,
            library: bool,
        ) {
            let count = count.max(1);
            self.props.selected = Self::clamp_index(selected, count);
            self.props.ack = self.props.ack.max(ack);
            self.leading = leading;
            self.props.library = leading && library;
            if !self.configured {
                self.configured = true;
                self.count = count;
                self.order = order;
                let anchor = self.props.library.then_some(self.props.selected as usize);
                self.jump(self.props.selected, false, anchor);
                self.emit_state("selected");
                return;
            }
            if count != self.count
                || order
                    .as_ref()
                    .is_some_and(|o| Some(o) != self.order.as_ref())
            {
                let mut index = self.props.selected;
                let old = self.order.clone();
                let view = self.view();
                self.count = count;
                self.order = order.clone();
                if self.props.ack < self.selection_sequence
                    && let Some(old) = old
                    && view.home >= 0
                    && let Some(id) = old.get(view.home as usize)
                    && let Some(moved) = order.as_ref().and_then(|o| o.iter().position(|x| x == id))
                {
                    index = moved as i32;
                }
                let stay = view.at_leading && self.leading;
                self.cancel_motion();
                self.place(index, stay.then_some(index as usize));
                self.reconcile();
                return;
            }
            if !self.leading {
                self.lead_on_rest = false;
            }
            if !self.leading && self.anchor.is_some() && self.phase != Phase::Tracking {
                let view = self.view();
                if view.at_leading {
                    let v = towards(view.home as f32, self.position, self.coasting());
                    self.settle(view.home, v, false);
                    return;
                }
                if self.phase == Phase::Idle {
                    self.anchor = None;
                }
            }
            self.reconcile();
        }

        fn sync(&mut self, order: Option<Vec<String>>) {
            let Some(order) = order.filter(|o| !o.is_empty()) else {
                return;
            };
            if Some(&order) == self.order.as_ref() {
                return;
            }
            let home = self.view().home;
            let current = self
                .order
                .as_ref()
                .filter(|_| home >= 0)
                .and_then(|o| o.get(home as usize))
                .filter(|id| order.contains(id))
                .cloned();
            let id = current.unwrap_or_else(|| {
                order[Self::clamp_index(self.props.selected, order.len()) as usize].clone()
            });
            self.select(&id, order);
        }

        fn switch_to(&mut self, index: i32, order: Option<Vec<String>>) -> bool {
            if !self.configured {
                return false;
            }
            self.sync(order);
            let target = Self::clamp_index(index, self.count);
            if let Some(anchor) = self.anchor
                && target != page(anchor)
                && self.position < anchor as f32
            {
                self.reanchor(target as usize);
            }
            let v = towards(target as f32, self.position, self.coasting());
            self.settle(target, v, false);
            true
        }

        fn step(&mut self, delta: i32, wrap: bool, order: Option<Vec<String>>) -> bool {
            if !self.configured {
                return false;
            }
            self.sync(order);
            match step_action(
                self.anchor,
                self.selected,
                self.leading,
                self.count,
                delta,
                wrap,
            ) {
                StepAction::Stay => true,
                StepAction::Lead => self.lead(true, true),
                StepAction::Switch(index) => self.switch_to(index as i32, None),
            }
        }

        fn lead(&mut self, open: bool, animated: bool) -> bool {
            if !self.configured || !(self.leading || !open) {
                return false;
            }
            if !open && !animated {
                self.lead_on_rest = false;
                if self.anchor.is_none() {
                    return true;
                }
                let target = self.view().home;
                self.cancel_motion();
                self.jump(target, true, None);
                self.emit_state("selected");
                return true;
            }
            let v = self.coasting();
            if !open {
                self.lead_on_rest = false;
                if let Some(anchor) = self.anchor {
                    let target = page(anchor);
                    self.settle(target, towards(target as f32, self.position, v), false);
                }
                return true;
            }
            if self.anchor.is_none() {
                if self.position < self.selected as f32 {
                    let target = self.selected;
                    self.settle(target, towards(target as f32, self.position, v), true);
                    return true;
                }
                self.anchor = usize::try_from(self.selected).ok();
            }
            let target = self.view().floor;
            self.settle(target, towards(target as f32, self.position, v), false);
            true
        }

        fn select(&mut self, profile: &str, ids: Vec<String>) -> bool {
            if !self.configured {
                return false;
            }
            let Some(index) = ids.iter().position(|id| id == profile) else {
                return false;
            };
            if let Some(anchor) = self.anchor
                && self.position < anchor as f32
            {
                self.count = ids.len();
                self.order = Some(ids);
                self.reanchor(index);
                self.emit_position();
                self.emit_state("selected");
                return true;
            }
            self.cancel_motion();
            self.count = ids.len();
            self.order = Some(ids);
            self.jump(index as i32, true, None);
            self.emit_state("selected");
            true
        }

        fn cancel_tracking(&mut self) -> bool {
            if self.phase != Phase::Tracking {
                return false;
            }
            self.settle(self.selected, 0.0, false);
            true
        }

        fn begin_tracking(&mut self) {
            self.stop_spring();
            self.lead_on_rest = false;
            if self.anchor.is_none() && self.leading && self.selected == 0 {
                self.anchor = Some(0);
            }
            self.velocity = 0.0;
            self.phase = Phase::Tracking;
            self.sequence = self.next_sequence();
            self.emit_state("began");
        }

        fn track_to(&mut self, position: f32) {
            self.position = position;
            self.emit_position();
        }

        fn coasting(&self) -> f32 {
            if self.phase == Phase::Settling {
                self.velocity
            } else {
                0.0
            }
        }

        fn settle(&mut self, target: i32, v: f32, lead_on_rest: bool) {
            if target != self.selected {
                self.selected = target;
                self.sequence = self.next_sequence();
                self.selection_sequence = self.sequence;
                self.emit_state("selected");
            }
            self.stop_spring();
            self.lead_on_rest = lead_on_rest;
            if self.clock.reduced {
                self.rest(target);
                return;
            }
            self.phase = Phase::Settling;
            self.velocity = v;
            self.spring = Some(Spring {
                from: self.position,
                target: target as f32,
                velocity: v,
                start: self.clock.time,
            });
            self.clock.motions += 1;
            self.clock.frame_due = true;
        }

        fn reconcile(&mut self) {
            if self.phase != Phase::Idle || self.props.ack < self.selection_sequence {
                return;
            }
            let view = self.view();
            if view.home != self.props.selected {
                let anchor = self.props.library.then_some(self.props.selected as usize);
                self.place(self.props.selected, anchor);
            } else if self.props.library != view.at_leading {
                self.lead(self.props.library, true);
            }
        }

        fn place(&mut self, index: i32, anchor: Option<usize>) {
            let was = self.view().at_leading;
            self.jump(index, false, anchor);
            if self.view().at_leading != was {
                self.emit_state("selected");
            }
        }

        fn jump(&mut self, index: i32, selection: bool, anchor: Option<usize>) {
            self.anchor = anchor;
            let target = anchor.map_or(index, |anchor| page(anchor) - 1);
            self.selected = target;
            self.position = target as f32;
            self.velocity = 0.0;
            self.sequence = self.next_sequence();
            if selection {
                self.selection_sequence = self.sequence;
            }
            self.emit_position();
        }

        fn reanchor(&mut self, index: usize) {
            let Some(anchor) = self.anchor else {
                return;
            };
            let shift = page(index) - page(anchor);
            self.anchor = Some(index);
            self.position += shift as f32;
            self.selected += shift;
            if let Some(spring) = self.spring.as_mut() {
                spring.from += shift as f32;
                spring.target += shift as f32;
            }
            self.sequence = self.next_sequence();
            self.selection_sequence = self.sequence;
        }

        fn frame(&mut self) {
            let Some(spring) = self.spring else {
                return;
            };
            self.clock.frame_due = false;
            let elapsed = (self.clock.time - spring.start).max(0.0) as f32;
            let (x, v) = crate::swipe_pager::critically_damped(
                spring.from,
                spring.target,
                spring.velocity,
                elapsed,
            );
            let offset = x - spring.target;
            if offset.abs() < REST_DISPLACEMENT && v.abs() < REST_SPEED {
                self.stop_spring();
                self.rest(spring.target.round() as i32);
                return;
            }
            self.position = x;
            self.velocity = v;
            self.emit_position();
            self.clock.frame_due = true;
        }

        fn rest(&mut self, target: i32) {
            self.position = target as f32;
            self.velocity = 0.0;
            self.phase = Phase::Idle;
            if self
                .anchor
                .is_some_and(|anchor| self.selected >= page(anchor))
            {
                self.anchor = None;
            }
            self.sequence = self.next_sequence();
            self.emit_position();
            self.emit_state("settled");
            if self.lead_on_rest {
                self.lead_on_rest = false;
                if self.lead(true, true) {
                    return;
                }
            }
            self.reconcile();
        }

        fn stop_spring(&mut self) {
            self.spring = None;
            self.clock.frame_due = false;
        }

        fn cancel_motion(&mut self) {
            self.stop_spring();
            self.lead_on_rest = false;
            self.phase = Phase::Idle;
            self.velocity = 0.0;
        }

        fn emit_position(&mut self) {
            let view = self.view();
            self.positions.push((view.page_position, view.lead));
        }

        fn selected_id(&self) -> Option<String> {
            if self.view().at_leading || self.selected < 0 {
                return None;
            }
            self.order
                .as_ref()
                .and_then(|o| o.get(self.selected as usize))
                .cloned()
        }

        fn emit_state(&mut self, phase: &'static str) {
            let view = self.view();
            let event = StateEvent {
                phase,
                selected: if view.at_leading { -1 } else { view.home },
                leading: view.at_leading,
                profile: self.selected_id(),
            };
            self.states.push(event);
        }

        fn tick(&mut self, gap: f64) {
            self.clock.time += gap;
            if self.clock.frame_due {
                self.frame();
            }
        }

        fn snapshot(&self, key: &str) -> Value {
            let view = self.view();
            match key {
                "selected" => (if view.at_leading { -1 } else { view.home }).into(),
                "position" => f64::from(self.position).into(),
                "phase" => self.phase.name().into(),
                "leading" => view.at_leading.into(),
                "lead" => f64::from(view.lead).into(),
                "profileId" => self.selected_id().map_or(Value::Null, Value::from),
                other => panic!("unknown snapshot key {other}"),
            }
        }

        fn debug(&self, key: &str) -> Value {
            match key {
                "anchor" => self.anchor.map_or(Value::Null, Value::from),
                "home" => self.view().home.into(),
                other => self.snapshot(other),
            }
        }
    }

    struct Marks {
        states: usize,
        positions: usize,
    }

    fn order_of(value: Option<&Value>) -> Option<Vec<String>> {
        value.and_then(Value::as_array).map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
    }

    fn same(actual: &Value, expected: &Value) -> bool {
        match (actual.as_f64(), expected.as_f64()) {
            (Some(a), Some(e)) => (a - e).abs() < 1e-4,
            _ => actual == expected,
        }
    }

    fn run(machine: &mut Machine, step: &Value, marks: &mut Marks, name: &str) {
        if let Some(reduced) = step.get("reduceMotion").and_then(Value::as_bool) {
            machine.clock.reduced = reduced;
            return;
        }
        if let Some(config) = step.get("configure") {
            let ack = config
                .get("ackOffset")
                .and_then(Value::as_i64)
                .map_or(0, |offset| {
                    (machine.selection_sequence as i64 + offset).max(0) as u64
                });
            machine.configure(
                config["selected"].as_i64().unwrap_or(0) as i32,
                config["count"].as_u64().unwrap_or(1) as usize,
                ack,
                order_of(config.get("order")),
                config
                    .get("leading")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                config
                    .get("library")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            );
            return;
        }
        if let Some(frames) = step.get("frames").and_then(Value::as_u64) {
            let gap = step.get("gap").and_then(Value::as_f64).unwrap_or(FRAME);
            for _ in 0..frames {
                machine.tick(gap);
            }
            return;
        }
        if step.get("settle").is_some() {
            let mut ticks = 0;
            while machine.clock.frame_due && ticks < 2000 {
                machine.tick(FRAME);
                ticks += 1;
            }
            assert!(
                !machine.clock.frame_due,
                "{name}: the pages never came to rest"
            );
            machine.clock.motions = 0;
            return;
        }
        if let Some(expect) = step.get("expect") {
            check(machine, expect, marks, name);
            return;
        }
        if let Some(track) = step.get("track").and_then(Value::as_f64) {
            if machine.phase != Phase::Tracking {
                machine.begin_tracking();
            }
            machine.track_to(track as f32);
            return;
        }
        let order = order_of(step.get("order"));
        let returned = if let Some(index) = step.get("switchTo").and_then(Value::as_i64) {
            machine.switch_to(index as i32, order)
        } else if let Some(delta) = step.get("step").and_then(Value::as_i64) {
            let wrap = step.get("wrap").and_then(Value::as_bool).unwrap_or(false);
            machine.step(delta as i32, wrap, order)
        } else if let Some(open) = step.get("lead").and_then(Value::as_bool) {
            let animated = step
                .get("animated")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            machine.lead(open, animated)
        } else if let Some(profile) = step.get("select").and_then(Value::as_str) {
            machine.select(profile, order.unwrap_or_default())
        } else if step.get("cancelTracking").is_some() {
            machine.cancel_tracking()
        } else {
            panic!("{name}: unknown step {step}");
        };
        if let Some(expected) = step.get("returns").and_then(Value::as_bool) {
            assert_eq!(returned, expected, "{name}: {step}");
        }
    }

    fn check(machine: &mut Machine, expect: &Value, marks: &mut Marks, name: &str) {
        let shown = &machine.positions[marks.positions.saturating_sub(1)..];
        let moved: Vec<f32> = shown.iter().map(|(page, lead)| page - lead).collect();
        if let Some(states) = expect.get("states").and_then(Value::as_array) {
            let actual: Vec<Value> = machine.states[marks.states..]
                .iter()
                .map(|event| {
                    serde_json::json!([event.phase, event.selected, event.leading, event.profile])
                })
                .collect();
            assert_eq!(&actual, states, "{name}: states");
        }
        if let Some(snapshot) = expect.get("snapshot").and_then(Value::as_object) {
            for (key, value) in snapshot {
                let actual = machine.snapshot(key);
                assert!(
                    same(&actual, value),
                    "{name}: snapshot.{key} {actual} != {value}"
                );
            }
        }
        if let Some(debug) = expect.get("debug").and_then(Value::as_object) {
            for (key, value) in debug {
                let actual = machine.debug(key);
                assert!(
                    same(&actual, value),
                    "{name}: debug.{key} {actual} != {value}"
                );
            }
        }
        if let Some(moving) = expect.get("moving").and_then(Value::as_bool) {
            assert_eq!(machine.clock.frame_due, moving, "{name}: moving");
        }
        if let Some(motions) = expect.get("motions").and_then(Value::as_u64) {
            assert_eq!(machine.clock.motions as u64, motions, "{name}: motions");
        }
        if let Some(smooth) = expect.get("smooth").and_then(Value::as_f64) {
            for pair in moved.windows(2) {
                assert!(
                    f64::from((pair[1] - pair[0]).abs()) <= smooth,
                    "{name}: jumped from {} to {}",
                    pair[0],
                    pair[1]
                );
            }
        }
        if let Some(still) = expect.get("pagesStill").and_then(Value::as_f64) {
            assert!(
                shown
                    .iter()
                    .skip(1)
                    .all(|(page, _)| f64::from(*page) == still),
                "{name}: the pages moved"
            );
        }
        if expect.get("monotonic").and_then(Value::as_bool) == Some(true) {
            for pair in moved.windows(2) {
                assert!(pair[1] >= pair[0], "{name}: went back");
            }
        }
        marks.states = machine.states.len();
        marks.positions = machine.positions.len();
        machine.clock.motions = 0;
    }

    #[test]
    fn every_pager_transition_in_the_shared_fixture_replays() {
        let scenarios: Vec<Value> = serde_json::from_str(FIXTURE).expect("the fixture parses");
        assert!(scenarios.len() >= 20, "{}", scenarios.len());
        for scenario in &scenarios {
            let name = scenario["name"].as_str().unwrap_or("unnamed");
            let mut machine = Machine::new();
            let mut marks = Marks {
                states: 0,
                positions: 0,
            };
            for step in scenario["steps"].as_array().into_iter().flatten() {
                run(&mut machine, step, &mut marks, name);
            }
        }
    }
}
