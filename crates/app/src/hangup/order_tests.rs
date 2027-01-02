use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Handler {
    Chromium,
    Default,
    Ours,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Step {
    RegisterSource,
    SwapHandler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Hangup {
    Coming,
    BeforeReset,
    BeforeTelling,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct App {
    handler: Handler,
    source: bool,
    left: &'static [Step],
    hangups: [Hangup; 3],
    came_early: bool,
    asked_to_quit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Problem {
    Ended,
    EndedAfterAnEarlyHangup,
    Lost,
}

impl App {
    fn take_over(&self) -> Option<App> {
        let (step, left) = self.left.split_first()?;
        let mut next = App {
            left,
            ..self.clone()
        };
        match step {
            Step::RegisterSource => next.source = true,
            Step::SwapHandler => next.handler = Handler::Ours,
        }
        Some(next)
    }

    fn hang_up(&self, which: usize) -> Option<Result<App, Problem>> {
        let mut next = self.clone();
        next.hangups[which] = match self.hangups[which] {
            Hangup::Coming => {
                next.came_early |= !self.left.is_empty();
                next.asked_to_quit |= self.source;
                match self.handler {
                    Handler::Chromium => Hangup::BeforeReset,
                    Handler::Default if self.came_early => {
                        return Some(Err(Problem::EndedAfterAnEarlyHangup));
                    }
                    Handler::Default => return Some(Err(Problem::Ended)),
                    Handler::Ours if !self.source => return Some(Err(Problem::Lost)),
                    Handler::Ours => Hangup::Over,
                }
            }
            Hangup::BeforeReset => {
                next.handler = Handler::Default;
                Hangup::BeforeTelling
            }
            Hangup::BeforeTelling => {
                next.asked_to_quit = true;
                Hangup::Over
            }
            Hangup::Over => return None,
        };
        Some(Ok(next))
    }
}

fn every_order(steps: &'static [Step]) -> Vec<Problem> {
    let mut open = vec![App {
        handler: Handler::Chromium,
        source: false,
        left: steps,
        hangups: [Hangup::Coming; 3],
        came_early: false,
        asked_to_quit: false,
    }];
    let mut seen = HashSet::new();
    let mut problems = HashSet::new();
    while let Some(app) = open.pop() {
        if !seen.insert(app.clone()) {
            continue;
        }
        let all_over = app.hangups == [Hangup::Over; 3];
        assert!(!all_over || app.asked_to_quit, "nobody heard {app:?}");
        open.extend(app.take_over());
        for next in (0..3).filter_map(|which| app.hang_up(which)) {
            match next {
                Ok(next) => open.push(next),
                Err(problem) => drop(problems.insert(problem)),
            }
        }
    }
    let mut problems: Vec<_> = problems.into_iter().collect();
    problems.sort();
    problems
}

#[test]
fn in_every_order_a_hangup_is_heard_and_ends_the_app_only_after_one_that_beat_the_takeover() {
    use Step::{RegisterSource, SwapHandler};
    assert_eq!(
        every_order(&[RegisterSource, SwapHandler]),
        [Problem::EndedAfterAnEarlyHangup]
    );
    assert_eq!(every_order(&[]), [Problem::Ended]);
    assert_eq!(
        every_order(&[SwapHandler, RegisterSource]),
        [Problem::EndedAfterAnEarlyHangup, Problem::Lost]
    );
}
