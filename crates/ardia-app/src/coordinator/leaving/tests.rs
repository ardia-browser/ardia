use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use ardia_state::actions::Action;
use serde_json::json;

use super::*;
use crate::tab_lifecycle::tests::World;

const PAGE_PROCESS: u32 = 4_000_001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    TimePasses,
    QuestionShows,
    CloseAgain,
    Stay,
    Leave,
}

const STEPS: [Step; 5] = [
    Step::TimePasses,
    Step::QuestionShows,
    Step::CloseAgain,
    Step::Stay,
    Step::Leave,
];

struct Closing {
    world: World,
    tab: TabId,
    page: EngineTabId,
    passed: Arc<AtomicU64>,
}

impl Closing {
    fn new(shares_with: Option<usize>) -> Self {
        ENDED.with_borrow_mut(Vec::clear);
        let world = World::new(2);
        let tab = world.hidden[0].clone();
        let page = world.engine_tab(&tab);
        let session = |tab: &TabId| {
            let page = world.engine_tab(tab);
            world.engine.tab_info(page).unwrap().tab_id
        };
        let own = session(&tab);
        let mut in_its_process = vec![own];
        in_its_process.extend(shares_with.map(|other| session(&world.hidden[other])));
        let front = session(&world.front);
        world
            .engine
            .set_service_handler("ac_tasks_list", move |_, _| {
                let mut tasks = vec![
                    json!({ "type": "browser", "pid": std::process::id(), "tabIds": [own] }),
                    json!({ "type": "renderer", "pid": 7, "tabIds": [front] }),
                    json!({ "type": "gpu", "pid": 9, "tabIds": [] }),
                ];
                tasks.extend(in_its_process.iter().map(
                    |tab| json!({ "type": "renderer", "pid": PAGE_PROCESS, "tabIds": [tab] }),
                ));
                Ok(json!({ "tasks": tasks }))
            });
        let passed = Arc::new(AtomicU64::new(0));
        let (start, reading) = (Instant::now(), Arc::clone(&passed));
        world
            .app
            .set_clock(move || start + Duration::from_secs(reading.load(Ordering::Acquire)));
        world.engine.set_asks_before_leaving(page, true).unwrap();
        let closing = Self {
            world,
            tab,
            page,
            passed,
        };
        closing.take(Step::CloseAgain);
        assert_eq!(closing.world.engine.leave_prompts(), [closing.page]);
        closing
    }

    fn settle(&self) {
        for _ in 0..6 {
            self.world.app.poll_parked();
            self.world.pump();
        }
    }

    fn take(&self, step: Step) {
        let (app, engine) = (&self.world.app, &self.world.engine);
        match step {
            Step::TimePasses => {
                self.passed
                    .fetch_add(ANSWER_LIMIT.as_secs(), Ordering::AcqRel);
                app.clock().moved();
            }
            Step::QuestionShows => engine.emit(self.question()),
            Step::CloseAgain => {
                let _ = app.dispatch_action(Action::CloseTabs {
                    tabs: vec![self.tab.clone()],
                    last_closes_window: false,
                });
            }
            Step::Stay | Step::Leave => {
                engine.answer_leave_prompt(self.page, step == Step::Leave);
            }
        }
        self.settle();
    }

    fn question(&self) -> EngineEvent {
        EngineEvent::ActivationRequested {
            tab: self.page,
            reason: "page".into(),
            from_other_app: false,
        }
    }

    fn open(&self) -> bool {
        let state = self.world.app.store().snapshot();
        state.tab(self.tab.as_str()).is_some()
    }
}

fn ended() -> Vec<u32> {
    ENDED.with_borrow(Clone::clone)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    Asking,
    QuestionOnScreen,
    ProcessEnded,
    Stays,
    Closed,
}

fn expected_after(before: Expected, step: Step) -> Option<Expected> {
    use Expected::{Asking, Closed, ProcessEnded, QuestionOnScreen, Stays};
    match (before, step) {
        (Stays, Step::CloseAgain) => Some(Asking),
        (_, Step::CloseAgain) => Some(before),
        (Asking, Step::TimePasses) => Some(ProcessEnded),
        (Asking, Step::QuestionShows) => Some(QuestionOnScreen),
        (ProcessEnded, Step::TimePasses | Step::Leave) => Some(Closed),
        (QuestionOnScreen, Step::TimePasses) => Some(QuestionOnScreen),
        (Asking | QuestionOnScreen, Step::Stay) => Some(Stays),
        (Asking | QuestionOnScreen, Step::Leave) => Some(Closed),
        _ => None,
    }
}

#[test]
fn a_page_that_never_answers_closes_and_a_question_on_screen_is_never_taken_away() {
    let mut open = vec![(Vec::new(), Expected::Asking, false)];
    let mut walked = 0;
    while let Some((steps, state, process_ended)) = open.pop() {
        let closing = Closing::new(None);
        for step in &steps {
            closing.take(*step);
        }
        walked += 1;
        assert_eq!(closing.open(), state != Expected::Closed, "{steps:?}");
        let processes = vec![PAGE_PROCESS; usize::from(process_ended)];
        assert_eq!(ended(), processes, "{steps:?}");
        if steps.len() == 5 {
            continue;
        }
        for step in STEPS {
            if let Some(next) = expected_after(state, step) {
                let mut steps: Vec<Step> = steps.clone();
                steps.push(step);
                open.push((steps, next, process_ended || next == Expected::ProcessEnded));
            }
        }
    }
    assert!(walked > 60, "{walked} orders");
}

#[test]
fn a_question_that_shows_as_the_time_ends_still_counts() {
    let closing = Closing::new(None);
    let app = &closing.world.app;
    closing
        .passed
        .store(ANSWER_LIMIT.as_secs(), Ordering::Release);
    closing.world.engine.emit(closing.question());
    app.clock().moved();
    app.poll_parked();
    closing.settle();
    closing.take(Step::TimePasses);
    assert!(closing.open());
    assert_eq!(ended(), Vec::<u32>::new());
    closing.take(Step::Leave);
    assert!(!closing.open());
}

#[test]
fn a_process_another_open_tab_uses_is_kept_until_that_tab_closes_too() {
    let mut closing = Closing::new(Some(1));
    closing.take(Step::TimePasses);
    assert!(closing.open());
    closing.take(Step::TimePasses);
    assert!(!closing.open(), "the tab closes all the same");
    assert_eq!(ended(), Vec::<u32>::new(), "the other tab keeps its page");
    closing.tab = closing.world.hidden[1].clone();
    closing.page = closing.world.engine_tab(&closing.tab);
    let engine = &closing.world.engine;
    engine.set_asks_before_leaving(closing.page, true).unwrap();
    closing.take(Step::CloseAgain);
    closing.take(Step::TimePasses);
    assert_eq!(ended(), [PAGE_PROCESS]);
}

#[test]
fn a_process_is_really_ended() {
    let (program, arguments) = if cfg!(windows) {
        ("ping", ["-n", "60", "127.0.0.1"].as_slice())
    } else {
        ("sleep", ["60"].as_slice())
    };
    let mut child = std::process::Command::new(program)
        .args(arguments)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(crate::platform::ending::end_child(child.id()));
    assert!(!child.wait().unwrap().success());
}
