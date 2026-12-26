use crate::{ScrollPhase, TouchPhase};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchpadSignal {
    Touch,
    Move,
    Lift,
    Rest,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Touching {
        began: bool,
    },
    Coasting {
        began: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchpadPhase {
    pub gesture: ScrollPhase,
    pub momentum: ScrollPhase,
}

impl TouchpadPhase {
    const fn gesture(gesture: ScrollPhase) -> Self {
        Self {
            gesture,
            momentum: ScrollPhase::None,
        }
    }

    const fn momentum(momentum: ScrollPhase) -> Self {
        Self {
            gesture: ScrollPhase::None,
            momentum,
        }
    }

    pub fn touch_phase(self) -> TouchPhase {
        match (self.gesture, self.momentum) {
            (ScrollPhase::Began, _) => TouchPhase::Started,
            (ScrollPhase::Ended, _) | (_, ScrollPhase::Ended) => TouchPhase::Ended,
            (ScrollPhase::Cancelled, _) | (_, ScrollPhase::Cancelled) => TouchPhase::Cancelled,
            _ => TouchPhase::Moved,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchpadAxes {
    horizontal: bool,
    vertical: bool,
}

impl TouchpadAxes {
    pub fn moved(&mut self, horizontal: bool) {
        if horizontal {
            self.horizontal = true;
        } else {
            self.vertical = true;
        }
    }

    pub fn stopped(&mut self, horizontal: bool) {
        if horizontal {
            self.horizontal = false;
        } else {
            self.vertical = false;
        }
    }

    pub fn idle(&self) -> bool {
        !self.horizontal && !self.vertical
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchpadPhases {
    stage: Stage,
}

impl TouchpadPhases {
    pub fn active(&self) -> bool {
        self.stage != Stage::Idle
    }

    pub fn next(&mut self, signal: TouchpadSignal) -> Option<TouchpadPhase> {
        let (stage, phase) = match (self.stage, signal) {
            (Stage::Idle | Stage::Touching { began: false }, TouchpadSignal::Move) => (
                Stage::Touching { began: true },
                Some(TouchpadPhase::gesture(ScrollPhase::Began)),
            ),
            (Stage::Touching { began: true }, TouchpadSignal::Move) => (
                self.stage,
                Some(TouchpadPhase::gesture(ScrollPhase::Changed)),
            ),
            (Stage::Coasting { began: false }, TouchpadSignal::Move) => (
                Stage::Coasting { began: true },
                Some(TouchpadPhase::momentum(ScrollPhase::Began)),
            ),
            (Stage::Coasting { began: true }, TouchpadSignal::Move) => (
                self.stage,
                Some(TouchpadPhase::momentum(ScrollPhase::Changed)),
            ),
            (Stage::Touching { began }, TouchpadSignal::Touch) => (
                Stage::Touching { began: false },
                began.then_some(TouchpadPhase::gesture(ScrollPhase::Cancelled)),
            ),
            (Stage::Coasting { began }, TouchpadSignal::Touch) => (
                Stage::Touching { began: false },
                began.then_some(TouchpadPhase::momentum(ScrollPhase::Ended)),
            ),
            (Stage::Idle, TouchpadSignal::Touch) => (Stage::Touching { began: false }, None),
            (Stage::Touching { began }, TouchpadSignal::Lift) => (
                Stage::Coasting { began: false },
                began.then_some(TouchpadPhase::gesture(ScrollPhase::Ended)),
            ),
            (Stage::Idle | Stage::Coasting { .. }, TouchpadSignal::Lift) => (self.stage, None),
            (Stage::Touching { began }, TouchpadSignal::Rest) => (
                Stage::Idle,
                began.then_some(TouchpadPhase::gesture(ScrollPhase::Ended)),
            ),
            (Stage::Coasting { began }, TouchpadSignal::Rest) => (
                Stage::Idle,
                began.then_some(TouchpadPhase::momentum(ScrollPhase::Ended)),
            ),
            (Stage::Touching { began }, TouchpadSignal::Cancel) => (
                Stage::Idle,
                began.then_some(TouchpadPhase::gesture(ScrollPhase::Cancelled)),
            ),
            (Stage::Coasting { began }, TouchpadSignal::Cancel) => (
                Stage::Idle,
                began.then_some(TouchpadPhase::momentum(ScrollPhase::Cancelled)),
            ),
            (Stage::Idle, TouchpadSignal::Rest | TouchpadSignal::Cancel) => (Stage::Idle, None),
        };
        self.stage = stage;
        phase
    }
}

#[cfg(any(test, kani))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stream {
    open: bool,
}

#[cfg(any(test, kani))]
impl Stream {
    fn accept(&mut self, phase: ScrollPhase) {
        match phase {
            ScrollPhase::None => {}
            ScrollPhase::Began => {
                assert!(!self.open);
                self.open = true;
            }
            ScrollPhase::Changed => assert!(self.open),
            ScrollPhase::Ended | ScrollPhase::Cancelled => {
                assert!(self.open);
                self.open = false;
            }
            ScrollPhase::MayBegin | ScrollPhase::Stationary => unreachable!(),
        }
    }
}

#[cfg(any(test, kani))]
pub(crate) fn signal_of(code: u8) -> TouchpadSignal {
    match code % 5 {
        0 => TouchpadSignal::Touch,
        1 => TouchpadSignal::Move,
        2 => TouchpadSignal::Lift,
        3 => TouchpadSignal::Rest,
        _ => TouchpadSignal::Cancel,
    }
}

#[cfg(any(test, kani))]
pub(crate) fn check_signals(signals: &[TouchpadSignal]) {
    let mut phases = TouchpadPhases::default();
    let mut gesture = Stream::default();
    let mut momentum = Stream::default();
    for &signal in signals {
        let phase = phases.next(signal);
        if signal == TouchpadSignal::Move {
            assert!(phase.is_some());
        }
        if let Some(phase) = phase {
            assert!(
                phase.gesture == ScrollPhase::None || phase.momentum == ScrollPhase::None,
                "one event carries one phase"
            );
            assert!(phase.gesture != ScrollPhase::None || phase.momentum != ScrollPhase::None);
            gesture.accept(phase.gesture);
            momentum.accept(phase.momentum);
        }
        assert!(!(gesture.open && momentum.open));
        if matches!(signal, TouchpadSignal::Rest | TouchpadSignal::Cancel) {
            assert!(!phases.active());
            assert!(!gesture.open && !momentum.open);
        }
        if signal == TouchpadSignal::Touch {
            assert!(!gesture.open && !momentum.open);
        }
        if signal == TouchpadSignal::Lift {
            assert!(!gesture.open);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagonal_scroll_rests_only_once_every_moving_axis_stops() {
        for mut code in 0..4usize.pow(6) {
            let mut axes = TouchpadAxes::default();
            let mut moving = [false; 2];
            for _ in 0..6 {
                let horizontal = code % 2 == 1;
                let stop = (code / 2) % 2 == 1;
                code /= 4;
                moving[usize::from(horizontal)] = !stop;
                if stop {
                    axes.stopped(horizontal);
                } else {
                    axes.moved(horizontal);
                }
                assert_eq!(axes.idle(), moving == [false; 2]);
            }
        }
        let mut axes = TouchpadAxes::default();
        axes.moved(true);
        axes.moved(false);
        axes.stopped(false);
        assert!(!axes.idle(), "the horizontal swipe is still moving");
        axes.stopped(true);
        axes.moved(false);
        assert!(
            !axes.idle(),
            "movement later in the frame keeps the gesture open"
        );
        axes.stopped(false);
        assert!(axes.idle());
    }

    #[test]
    fn a_gesture_starts_and_ends_its_touch_with_its_phases() {
        let mut phases = TouchpadPhases::default();
        let touches: Vec<_> = [
            TouchpadSignal::Move,
            TouchpadSignal::Move,
            TouchpadSignal::Lift,
            TouchpadSignal::Move,
            TouchpadSignal::Cancel,
        ]
        .into_iter()
        .filter_map(|signal| phases.next(signal))
        .map(TouchpadPhase::touch_phase)
        .collect();
        assert_eq!(
            touches,
            [
                TouchPhase::Started,
                TouchPhase::Moved,
                TouchPhase::Ended,
                TouchPhase::Moved,
                TouchPhase::Cancelled,
            ]
        );
    }

    #[test]
    fn every_signal_sequence_yields_well_formed_phases() {
        const LENGTH: u32 = 8;
        for mut code in 0..5usize.pow(LENGTH) {
            let signals: Vec<TouchpadSignal> = (0..LENGTH)
                .map(|_| {
                    let signal = signal_of((code % 5) as u8);
                    code /= 5;
                    signal
                })
                .collect();
            check_signals(&signals);
        }
    }

    #[test]
    fn a_flick_reads_like_a_macos_trackpad_flick() {
        let mut phases = TouchpadPhases::default();
        let stream: Vec<_> = [
            TouchpadSignal::Touch,
            TouchpadSignal::Move,
            TouchpadSignal::Move,
            TouchpadSignal::Lift,
            TouchpadSignal::Move,
            TouchpadSignal::Move,
            TouchpadSignal::Rest,
        ]
        .into_iter()
        .filter_map(|signal| phases.next(signal))
        .map(|phase| (phase.gesture, phase.momentum))
        .collect();
        use ScrollPhase::*;
        assert_eq!(
            stream,
            [
                (Began, None),
                (Changed, None),
                (Ended, None),
                (None, Began),
                (None, Changed),
                (None, Ended),
            ]
        );
    }

    #[test]
    fn a_touch_during_coasting_ends_the_momentum_before_the_next_gesture() {
        let mut phases = TouchpadPhases::default();
        for signal in [
            TouchpadSignal::Move,
            TouchpadSignal::Lift,
            TouchpadSignal::Move,
        ] {
            phases.next(signal);
        }
        assert_eq!(
            phases.next(TouchpadSignal::Touch),
            Some(TouchpadPhase::momentum(ScrollPhase::Ended))
        );
        assert_eq!(
            phases.next(TouchpadSignal::Move),
            Some(TouchpadPhase::gesture(ScrollPhase::Began))
        );
    }

    #[test]
    fn a_scroll_without_coasting_ends_at_rest() {
        let mut phases = TouchpadPhases::default();
        phases.next(TouchpadSignal::Move);
        assert_eq!(
            phases.next(TouchpadSignal::Rest),
            Some(TouchpadPhase::gesture(ScrollPhase::Ended))
        );
        assert_eq!(phases.next(TouchpadSignal::Rest), Option::None);
        assert!(!phases.active());
    }
}
