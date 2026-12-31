use smallvec::SmallVec;
use std::mem;

pub(super) const DRAWABLES: usize = 3;

#[derive(Clone, Debug, Default)]
pub(super) enum QueueReturn<D, T> {
    #[default]
    Bound,
    Leaving {
        held: Option<D>,
        filled: SmallVec<[T; DRAWABLES]>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LinkFrame {
    Hold,
    Fill,
    Show,
}

impl<D: Clone, T> QueueReturn<D, T> {
    pub(super) fn is_leaving(&self) -> bool {
        matches!(self, Self::Leaving { .. })
    }

    pub(super) fn has_drawables(&self) -> bool {
        match self {
            Self::Bound => false,
            Self::Leaving { held, filled } => held.is_some() || !filled.is_empty(),
        }
    }

    pub(super) fn leave(&mut self) {
        if !self.is_leaving() {
            *self = Self::Leaving {
                held: None,
                filled: SmallVec::new(),
            };
        }
    }

    pub(super) fn cancel(&mut self) {
        *self = Self::Bound;
    }

    pub(super) fn offer(
        &mut self,
        offered: &mut D,
        is_filled: impl Fn(&D, &T) -> bool,
    ) -> Option<LinkFrame> {
        let Self::Leaving { held, filled } = self else {
            return None;
        };
        let is_filled = |drawable: &D| filled.iter().any(|earlier| is_filled(drawable, earlier));
        let Some(waiting) = held else {
            *held = Some(offered.clone());
            return Some(LinkFrame::Hold);
        };
        if filled.len() == DRAWABLES {
            return Some(LinkFrame::Show);
        }
        if is_filled(offered) {
            mem::swap(offered, waiting);
        }
        Some(if is_filled(offered) {
            LinkFrame::Hold
        } else {
            LinkFrame::Fill
        })
    }

    pub(super) fn filled(&mut self, drawable: T) {
        if let Self::Leaving { held, filled } = self {
            *held = None;
            filled.push(drawable);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Step {
        LinkFrame,
        SkippedLinkFrame,
        Moving,
        Changed,
        Release,
        ServerTakes,
        ScreenFollows,
        ServerDrops,
        Resize,
        GiveUp,
    }

    const STEPS: [Step; 10] = [
        Step::LinkFrame,
        Step::SkippedLinkFrame,
        Step::Moving,
        Step::Changed,
        Step::Release,
        Step::ServerTakes,
        Step::ScreenFollows,
        Step::ServerDrops,
        Step::Resize,
        Step::GiveUp,
    ];

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Rule {
        OverwritesEveryDrawable,
        CountsEveryDrawable,
        ShowsAfterOneFill,
        FillsWithoutHolding,
    }

    type Returning = Option<(Option<u32>, Vec<u32>)>;

    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    struct Window {
        rule: Rule,
        watched: bool,
        returning: Returning,
        surface: Option<u32>,
        drawn: u32,
        pictures: BTreeMap<u32, u32>,
        on_screen: u32,
        front: u32,
        waiting: Vec<u32>,
        free: Vec<u32>,
        next_id: u32,
    }

    impl Window {
        fn after_motion(rule: Rule, watched: bool) -> Self {
            Self {
                rule,
                watched,
                returning: None,
                surface: Some(2),
                drawn: 2,
                pictures: BTreeMap::from([(0, 1), (1, 0), (2, 0)]),
                on_screen: 0,
                front: 0,
                waiting: Vec::new(),
                free: vec![1, 2],
                next_id: 3,
            }
        }

        fn state(&self) -> QueueReturn<u32, u32> {
            match &self.returning {
                None => QueueReturn::Bound,
                Some((held, filled)) => QueueReturn::Leaving {
                    held: *held,
                    filled: filled.iter().copied().collect(),
                },
            }
        }

        fn keep(&mut self, state: QueueReturn<u32, u32>) {
            self.returning = match state {
                QueueReturn::Bound => None,
                QueueReturn::Leaving { held, filled } => Some((held, filled.into_vec())),
            };
        }

        fn held(&self) -> Option<u32> {
            self.returning.as_ref().and_then(|(held, _)| *held)
        }

        fn supply(&mut self) -> Option<u32> {
            let held = self.held();
            if let Some(id) = self.free.iter().copied().find(|id| Some(*id) != held) {
                return Some(id);
            }
            if 1 + self.waiting.len() + self.free.len() >= DRAWABLES {
                return None;
            }
            self.next_id += 1;
            self.free.push(self.next_id - 1);
            self.pictures.insert(self.next_id - 1, 0);
            Some(self.next_id - 1)
        }

        fn chrome(&mut self) {
            self.surface = Some(self.drawn);
            self.returning = None;
        }

        fn link_frame(&mut self, draws: bool) {
            let Some(mut id) = self.supply() else {
                return;
            };
            let filled = self
                .returning
                .as_ref()
                .map_or(0, |(_, filled)| filled.len());
            let mut state = self.state();
            let frame = match (self.rule, state.offer(&mut id, |a, b| a == b)) {
                (Rule::FillsWithoutHolding, Some(LinkFrame::Hold)) => Some(LinkFrame::Fill),
                (Rule::ShowsAfterOneFill, Some(_)) if filled > 0 => Some(LinkFrame::Show),
                (Rule::CountsEveryDrawable, Some(LinkFrame::Fill)) if filled > 0 => {
                    Some(LinkFrame::Show)
                }
                (_, frame) => frame,
            };
            self.keep(state);
            if !draws || self.surface.is_some() && matches!(frame, None | Some(LinkFrame::Hold)) {
                return;
            }
            if frame == Some(LinkFrame::Show) {
                self.surface = None;
                self.returning = None;
                self.free.retain(|free| *free != id);
                self.waiting.push(id);
                return;
            }
            if self.surface.is_some() {
                let mut state = self.state();
                state.filled(id);
                self.keep(state);
            }
            self.free.retain(|free| *free != id);
            self.pictures.insert(id, self.drawn);
            self.waiting.push(id);
        }

        fn take(&mut self) {
            if self.on_screen == self.front && !self.waiting.is_empty() {
                let next = self.waiting.remove(0);
                self.free.push(mem::replace(&mut self.front, next));
            }
        }

        fn step(&mut self, step: Step) {
            let seen = self.watched || self.surface.is_none();
            match step {
                Step::LinkFrame => self.link_frame(true),
                Step::SkippedLinkFrame => self.link_frame(false),
                Step::Moving => {
                    while self.surface.is_none() && !self.waiting.is_empty() {
                        self.on_screen = self.front;
                        self.take();
                    }
                    self.drawn += 1;
                    self.chrome();
                }
                Step::Changed => {
                    self.drawn += 1;
                    if self.surface.is_some() {
                        self.chrome();
                    } else {
                        self.link_frame(true);
                    }
                }
                Step::Release if self.surface.is_some() => {
                    let mut state = self.state();
                    state.leave();
                    self.keep(state);
                }
                Step::ServerTakes if seen => self.take(),
                Step::ScreenFollows if seen => self.on_screen = self.front,
                Step::ServerDrops if self.surface.is_some() && !self.waiting.is_empty() => {
                    let dropped = self.waiting.remove(0);
                    self.free.insert(0, dropped);
                }
                Step::Resize if self.surface.is_some() => {
                    if self.state().has_drawables() {
                        self.returning = None;
                    }
                    self.free.clear();
                    self.drawn += 1;
                    self.surface = Some(self.drawn);
                }
                Step::GiveUp => self.returning = None,
                Step::Release
                | Step::ServerTakes
                | Step::ScreenFollows
                | Step::ServerDrops
                | Step::Resize => {}
            }
            let shown = [self.on_screen, self.front];
            let used: Vec<u32> = shown
                .iter()
                .chain(&self.waiting)
                .chain(&self.free)
                .copied()
                .collect();
            self.pictures.retain(|id, _| used.contains(id));
        }

        fn picture(&self) -> u32 {
            self.surface.unwrap_or(self.pictures[&self.on_screen])
        }

        fn starves(mut self) -> bool {
            self.step(Step::GiveUp);
            self.surface.is_some() && self.supply().is_none()
        }

        fn settles(mut self) -> bool {
            self.watched = true;
            self.step(Step::GiveUp);
            for _ in 0..DRAWABLES {
                self.step(Step::ScreenFollows);
                self.step(Step::ServerTakes);
            }
            self.step(Step::Release);
            for _ in 0..12 {
                self.step(Step::LinkFrame);
                self.step(Step::ServerTakes);
                self.step(Step::ScreenFollows);
            }
            self.surface.is_none() && self.picture() == self.drawn
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct Found {
        stale: usize,
        starved: usize,
        stuck: usize,
    }

    fn explore(rule: Rule, length: u32) -> (usize, Found) {
        let mut seen = HashSet::from([true, false].map(|on| Window::after_motion(rule, on)));
        let mut frontier: Vec<_> = seen.iter().cloned().collect();
        let mut found = Found::default();
        for _ in 0..length {
            let mut next = Vec::new();
            for window in frontier {
                for step in STEPS {
                    let mut after = window.clone();
                    after.step(step);
                    if after.picture() < window.picture() {
                        found.stale += 1;
                    } else if seen.insert(after.clone()) {
                        found.starved += usize::from(after.clone().starves());
                        found.stuck += usize::from(!after.clone().settles());
                        next.push(after);
                    }
                }
            }
            frontier = next;
        }
        (seen.len(), found)
    }

    #[test]
    fn no_order_of_events_shows_an_older_picture_or_starves_the_link() {
        let (seen, found) = explore(Rule::OverwritesEveryDrawable, 12);
        assert!(seen > 5_000, "only {seen} states");
        assert_eq!(found, Found::default(), "in {seen} states");
    }

    #[test]
    fn counting_drawables_without_overwriting_them_would_show_an_older_picture() {
        assert!(explore(Rule::CountsEveryDrawable, 9).1.stale > 0);
    }

    #[test]
    fn showing_the_queue_after_one_fill_would_show_an_older_picture() {
        assert!(explore(Rule::ShowsAfterOneFill, 6).1.stale > 0);
    }

    #[test]
    fn filling_without_holding_would_starve_an_unwatched_window() {
        assert!(explore(Rule::FillsWithoutHolding, 6).1.starved > 0);
    }
}
