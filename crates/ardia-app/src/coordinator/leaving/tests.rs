use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use ardia_state::ProfileId;
use ardia_state::actions::{Action, NewTab};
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
    Stays,
    Closed,
}

fn expected_after(before: Expected, step: Step) -> Option<Expected> {
    use Expected::{Asking, Closed, QuestionOnScreen, Stays};
    match (before, step) {
        (Stays, Step::CloseAgain) => Some(Asking),
        (_, Step::CloseAgain) => Some(before),
        (Asking, Step::TimePasses) => Some(Closed),
        (Asking, Step::QuestionShows) => Some(QuestionOnScreen),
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
                let silent = state == Expected::Asking && step == Step::TimePasses;
                open.push((steps, next, process_ended || silent));
            }
        }
    }
    assert!(walked > 40, "{walked} orders");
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
    assert!(!closing.open(), "the tab closes without a second wait");
    assert_eq!(ended(), Vec::<u32>::new(), "the other tab keeps its page");
    let first = closing.page;
    closing.tab = closing.world.hidden[1].clone();
    closing.page = closing.world.engine_tab(&closing.tab);
    let engine = &closing.world.engine;
    engine.set_asks_before_leaving(closing.page, true).unwrap();
    closing.take(Step::CloseAgain);
    closing.take(Step::TimePasses);
    assert_eq!(ended(), [PAGE_PROCESS]);
    for page in [first, closing.page] {
        let engine = &closing.world.engine;
        assert!(engine.live_tabs().contains(&page), "its close waits");
        assert!(engine.answer_leave_prompt(page, true));
        assert!(!engine.live_tabs().contains(&page));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Leaves,
    Stays,
    Silent,
    AsksLateAndLeaves,
    AsksLateAndStays,
}

struct Sharing {
    world: World,
    passed: Arc<AtomicU64>,
    work: ProfileId,
    personal: ProfileId,
    tabs: [TabId; 2],
    pages: [EngineTabId; 2],
}

impl Sharing {
    fn new() -> Self {
        ENDED.with_borrow_mut(Vec::clear);
        let world = World::new(0);
        let app = &world.app;
        let state = app.store().snapshot();
        let window = state.window_order[0].clone();
        let personal = state.window(window.as_str()).unwrap().profile_id.clone();
        let created = Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        };
        let work = app.dispatch_action(created).unwrap().profile.unwrap();
        app.dispatch_quietly(Action::SwitchProfile {
            window: window.clone(),
            profile: work.clone(),
        });
        world.pump();
        let mut tabs = ["https://one.example/", "https://two.example/"].map(|url| {
            let tab = NewTab {
                url: Some(url.into()),
                profile: Some(work.clone()),
                ..NewTab::default()
            };
            let window = window.clone();
            let opened = app.dispatch_action(Action::NewTab { window, tab }).unwrap();
            world.pump();
            opened.tab.unwrap()
        });
        tabs.sort();
        let pages = tabs.each_ref().map(|tab| world.engine_tab(tab));
        let sessions = pages.map(|page| world.engine.tab_info(page).unwrap().tab_id);
        world
            .engine
            .set_service_handler("ac_tasks_list", move |_, _| {
                let tasks = [0, 1].map(|index| {
                    let process = PAGE_PROCESS + index as u32;
                    json!({ "type": "renderer", "pid": process, "tabIds": [sessions[index]] })
                });
                Ok(json!({ "tasks": tasks }))
            });
        let passed = Arc::new(AtomicU64::new(0));
        let (start, reading) = (Instant::now(), Arc::clone(&passed));
        app.set_clock(move || start + Duration::from_secs(reading.load(Ordering::Acquire)));
        for page in pages {
            world.engine.set_asks_before_leaving(page, true).unwrap();
        }
        let sharing = Self {
            world,
            passed,
            work,
            personal,
            tabs,
            pages,
        };
        sharing.share();
        sharing
    }

    fn share(&self) {
        let _ = self.world.app.dispatch_action(Action::ShareProfileData {
            profile: self.work.clone(),
            with: self.personal.clone(),
        });
        self.settle();
    }

    fn put_both_pages_in_one_process(&self) {
        let engine = &self.world.engine;
        let sessions = self.pages.map(|page| engine.tab_info(page).unwrap().tab_id);
        engine.set_service_handler("ac_tasks_list", move |_, _| {
            let page = json!({ "type": "renderer", "pid": PAGE_PROCESS, "tabIds": sessions });
            Ok(json!({ "tasks": [page] }))
        });
    }

    fn settle(&self) {
        for _ in 0..6 {
            self.world.app.poll_parked();
            self.world.pump();
        }
    }

    fn time_passes(&self) {
        self.passed
            .fetch_add(ANSWER_LIMIT.as_secs(), Ordering::AcqRel);
        self.world.app.clock().moved();
        self.settle();
    }

    fn answer(&self, page: usize, leave: bool) {
        assert!(
            self.world
                .engine
                .answer_leave_prompt(self.pages[page], leave)
        );
        self.settle();
    }

    fn first_answer(&self, page: usize, how: Page) {
        match how {
            Page::Leaves => self.answer(page, true),
            Page::Stays => self.answer(page, false),
            _ => self.time_passes(),
        }
    }

    fn shared(&self) -> bool {
        let state = self.world.app.store().snapshot();
        state.engine_profile(&self.work) == state.engine_profile(&self.personal)
    }
}

#[test]
fn pages_that_close_together_lose_nothing_unless_all_of_them_leave() {
    use Page::{AsksLateAndLeaves, AsksLateAndStays, Leaves, Silent, Stays};
    for first in [Leaves, Stays, Silent, AsksLateAndLeaves, AsksLateAndStays] {
        for second in [Leaves, Stays, Silent] {
            for another_tab in [false, true] {
                let case = format!("{first:?}, {second:?}, another tab: {another_tab}");
                let sharing = Sharing::new();
                let engine = &sharing.world.engine;
                assert_eq!(engine.leave_prompts(), [sharing.pages[0]], "{case}");
                sharing.first_answer(0, first);
                assert_eq!(ended(), Vec::<u32>::new(), "{case}: ended too early");
                if first != Stays {
                    assert!(engine.leave_prompts().contains(&sharing.pages[1]), "{case}");
                    if another_tab {
                        let state = sharing.world.app.store().snapshot();
                        sharing.world.app.dispatch_quietly(Action::NewTab {
                            window: state.window_order[0].clone(),
                            tab: NewTab {
                                url: Some("https://three.example/".into()),
                                profile: Some(sharing.work.clone()),
                                ..NewTab::default()
                            },
                        });
                        sharing.settle();
                    }
                    let asks_late = matches!(first, AsksLateAndLeaves | AsksLateAndStays);
                    if asks_late {
                        engine.emit(EngineEvent::ActivationRequested {
                            tab: sharing.pages[0],
                            reason: "page".into(),
                            from_other_app: false,
                        });
                        sharing.settle();
                    }
                    sharing.first_answer(1, second);
                    if asks_late && second != Stays {
                        assert!(!sharing.shared(), "{case}: the question was skipped");
                        assert_eq!(ended(), Vec::<u32>::new(), "{case}");
                        sharing.answer(0, first == AsksLateAndLeaves);
                    }
                }
                let stays = first == Stays || first == AsksLateAndStays || second == Stays;
                let goes_ahead = !stays && !another_tab;
                assert_eq!(sharing.shared(), goes_ahead, "{case}");
                let silent = [first, second]
                    .into_iter()
                    .zip(PAGE_PROCESS..)
                    .filter(|(page, _)| goes_ahead && *page == Silent)
                    .map(|(_, process)| process);
                assert_eq!(ended(), silent.collect::<Vec<_>>(), "{case}");
                if !goes_ahead {
                    let live = engine.live_tabs();
                    assert!(
                        sharing.pages.iter().all(|page| live.contains(page)),
                        "{case}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_silent_page_that_was_kept_closes_later_unless_its_question_shows() {
    for shows in [
        None,
        Some("before the action stops"),
        Some("after it stopped"),
    ] {
        let sharing = Sharing::new();
        let engine = &sharing.world.engine;
        let show = |when: &str| {
            if shows == Some(when) {
                engine.emit(EngineEvent::ActivationRequested {
                    tab: sharing.pages[0],
                    reason: "page".into(),
                    from_other_app: false,
                });
                sharing.settle();
            }
        };
        sharing.time_passes();
        show("before the action stops");
        sharing.answer(1, false);
        show("after it stopped");
        assert!(!sharing.shared());
        let close = || {
            let _ = sharing.world.app.dispatch_action(Action::CloseTabs {
                tabs: vec![sharing.tabs[0].clone()],
                last_closes_window: false,
            });
            sharing.settle();
        };
        let open = || {
            let state = sharing.world.app.store().snapshot();
            state.tab(sharing.tabs[0].as_str()).is_some()
        };
        close();
        assert!(open(), "{shows:?}");
        sharing.time_passes();
        assert_eq!(open(), shows.is_some(), "{shows:?}");
        let silent = vec![PAGE_PROCESS; usize::from(shows.is_none())];
        assert_eq!(ended(), silent, "{shows:?}");
        if shows.is_some() {
            sharing.answer(0, true);
            assert!(!open(), "{shows:?}");
        }
    }
}

#[test]
fn a_process_ends_when_all_its_pages_close_together() {
    for [first, second] in [
        [Page::Leaves, Page::Silent],
        [Page::Silent, Page::Leaves],
        [Page::Silent, Page::Silent],
    ] {
        let sharing = Sharing::new();
        sharing.put_both_pages_in_one_process();
        sharing.first_answer(0, first);
        assert_eq!(ended(), Vec::<u32>::new(), "{first:?}, {second:?}");
        sharing.first_answer(1, second);
        assert!(sharing.shared(), "{first:?}, {second:?}");
        assert_eq!(ended(), [PAGE_PROCESS], "{first:?}, {second:?}");
    }
}

#[test]
fn a_process_ends_when_its_other_page_closes_without_asking() {
    let sharing = Sharing::new();
    sharing.put_both_pages_in_one_process();
    sharing.answer(0, false);
    let engine = &sharing.world.engine;
    engine
        .set_asks_before_leaving(sharing.pages[1], false)
        .unwrap();
    sharing.share();
    sharing.time_passes();
    assert!(sharing.shared());
    assert_eq!(ended(), [PAGE_PROCESS]);

    let closing = Closing::new(Some(1));
    closing.take(Step::Stay);
    let _ = closing.world.app.dispatch_action(Action::CloseTabs {
        tabs: vec![closing.tab.clone(), closing.world.hidden[1].clone()],
        last_closes_window: false,
    });
    closing.settle();
    closing.take(Step::TimePasses);
    assert!(!closing.open());
    assert_eq!(ended(), [PAGE_PROCESS]);
}

#[test]
fn a_page_that_never_asked_keeps_its_process_if_the_action_changes_meanwhile() {
    for changes in [false, true] {
        let closing = Closing::new(None);
        closing.take(Step::Stay);
        let (app, engine) = (&closing.world.app, &closing.world.engine);
        let state = app.store().snapshot();
        let profile = state.profile_order[0].clone();
        let container = state.profiles[&profile].containers[1].id.clone();
        engine.set_asks_before_leaving(closing.page, false).unwrap();
        let move_in = |tab: &TabId| {
            let moved = Action::MoveTabToContainer {
                tab: tab.clone(),
                container: Some(container.clone()),
            };
            app.dispatch_action(moved).unwrap();
            closing.settle();
        };
        let tabs = closing.world.hidden.clone();
        tabs.iter().for_each(&move_in);
        let pages = [0, 1].map(|index| closing.world.engine_tab(&tabs[index]));
        let sessions = pages.map(|page| engine.tab_info(page).unwrap().tab_id);
        engine.set_service_handler("ac_tasks_list", move |_, _| {
            let page = json!({ "type": "renderer", "pid": PAGE_PROCESS, "tabIds": sessions });
            Ok(json!({ "tasks": [page] }))
        });
        engine.set_asks_before_leaving(pages[0], true).unwrap();
        let _ = app.dispatch_action(Action::DeleteContainer {
            profile,
            container: container.clone(),
        });
        closing.settle();
        assert_eq!(engine.leave_prompts(), [pages[0]]);
        if changes {
            move_in(&closing.world.front);
        }
        closing.take(Step::TimePasses);
        let processes = vec![PAGE_PROCESS; usize::from(!changes)];
        assert_eq!(ended(), processes, "changes: {changes}");
        assert_eq!(engine.live_tabs().contains(&pages[1]), changes);
    }
}

#[test]
fn a_process_with_a_page_ardia_doesnt_know_is_kept() {
    let closing = Closing::new(None);
    let engine = &closing.world.engine;
    let own = engine.tab_info(closing.page).unwrap().tab_id;
    engine.set_service_handler("ac_tasks_list", move |_, _| {
        let tasks = [own, own + 1_000]
            .map(|tab| json!({ "type": "renderer", "pid": PAGE_PROCESS, "tabIds": [tab] }));
        Ok(json!({ "tasks": tasks }))
    });
    closing.take(Step::TimePasses);
    assert!(!closing.open());
    assert_eq!(ended(), Vec::<u32>::new());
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
