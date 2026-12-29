use std::time::{Duration, Instant};

use gpui::{ExternalPaths, FileDropEvent, Pixels, Point};
use x11rb::protocol::{xinput, xproto};

const CHECK_INTERVAL: Duration = Duration::from_millis(250);
const ANSWER_LIMIT: Duration = Duration::from_secs(10);
pub(super) const LAST_WORD_AFTER: Duration = Duration::from_millis(20);
const PATIENCE: Duration = Duration::from_secs(1);
const ASKS_AGAIN: u32 = 25;
const DROP_LIMIT: Duration = Duration::from_secs(600);
const ASKS_FOR_THE_TIME: usize = 100;

pub(super) trait Outside {
    fn under(&self, at: PointerAt) -> Over;
    fn app(&self, window: xproto::Window) -> App;
    fn exists(&self, window: xproto::Window) -> bool;
    fn takes_the_selection(&self, at: xproto::Timestamp) -> bool;
    fn owns_the_selection(&self) -> bool;
    fn nobody_owns_the_selection(&self) -> bool;
    fn time_after(&self, pause: Duration) -> Option<xproto::Timestamp>;
    fn send(&self, target: Target, message: Message);
    fn tell(&self, window: xproto::Window, event: FileDropEvent);
    fn free_escape(&self);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Message {
    Enter,
    Position(PointerAt),
    Leave,
    Drop(xproto::Timestamp),
}

pub(super) struct FileDrag<O: Outside> {
    pub(super) outside: O,
    window: Option<xproto::Window>,
    paths: ExternalPaths,
    began: xproto::Timestamp,
    latest: xproto::Timestamp,
    lost_the_selection_at: Option<xproto::Timestamp>,
    over: Over,
    question: Question,
    held_back: Option<PointerAt>,
    stage: Stage,
    until: Instant,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Held,
    Released(PointerAt),
    Settled,
}

#[derive(Clone, Copy, PartialEq)]
enum Question {
    Closed,
    Asked(Instant),
    Answered(Instant),
}

#[derive(Clone, Copy)]
pub(super) enum Over {
    Nothing,
    Own(xproto::Window, Point<Pixels>),
    Other(Target),
}

impl Over {
    fn id(self) -> Option<xproto::Window> {
        match self {
            Over::Nothing => None,
            Over::Own(window, _) => Some(window),
            Over::Other(target) => Some(target.window),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PointerAt {
    pub(super) root: xproto::Window,
    pub(super) x: i16,
    pub(super) y: i16,
    pub(super) time: xproto::Timestamp,
}

impl PointerAt {
    pub(super) fn of(event: &xinput::ButtonPressEvent) -> Self {
        let [x, y] = [event.root_x, event.root_y].map(|value| (value >> 16) as i16);
        let (root, time) = (event.root, event.time);
        Self { root, x, y, time }
    }

    pub(super) fn packed(self) -> u32 {
        u32::from(self.x as u16) << 16 | u32::from(self.y as u16)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct App {
    pub(super) ids: u32,
    pub(super) process: Option<u32>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Target {
    pub(super) window: xproto::Window,
    pub(super) deliver_to: xproto::Window,
    pub(super) version: u32,
    pub(super) app: App,
    pub(super) accepts: bool,
    pub(super) asked_again: u32,
}

impl<O: Outside> FileDrag<O> {
    pub(super) fn new(
        outside: O,
        window: xproto::Window,
        paths: ExternalPaths,
        gesture: xproto::Timestamp,
        last: Option<&Self>,
    ) -> Option<Self> {
        let is_known = gesture != x11rb::CURRENT_TIME;
        let is_later = last.is_none_or(|last| !is_since(gesture, last.latest));
        let takes_it = |at: &xproto::Timestamp| outside.takes_the_selection(*at);
        let is_free = || outside.nobody_owns_the_selection() || outside.owns_the_selection();
        let in_time = Some(gesture).filter(|at| is_known && takes_it(at) && is_later);
        let began = in_time.or_else(|| {
            let now = is_free().then(|| next_time(&outside))?;
            now.filter(|now| is_free() && takes_it(now))
        })?;
        Some(Self {
            outside,
            window: Some(window),
            paths,
            began,
            latest: began,
            lost_the_selection_at: None,
            over: Over::Nothing,
            question: Question::Closed,
            held_back: None,
            stage: Stage::Held,
            until: Instant::now(),
        })
    }

    pub(super) fn moved(&mut self, at: PointerAt) {
        if self.window.is_none() {
            return;
        }
        let at = self.in_turn(at);
        if self.is_held() && self.question != Question::Closed {
            self.held_back = Some(at);
        } else {
            self.follow(at);
        }
    }

    fn in_turn(&mut self, at: PointerAt) -> PointerAt {
        if at.time != x11rb::CURRENT_TIME && is_since(self.latest, at.time) {
            self.latest = at.time;
        }
        let time = self.latest;
        PointerAt { time, ..at }
    }

    fn follow(&mut self, at: PointerAt) {
        let found = self.outside.under(at);
        let entered = found.id() != self.over.id();
        if entered {
            self.leave();
        } else if self.question != Question::Closed {
            self.held_back = Some(at);
            return;
        }
        match found {
            Over::Own(window, position) => {
                self.over = found;
                let event = if entered {
                    let paths = self.paths.clone();
                    FileDropEvent::Entered { position, paths }
                } else {
                    FileDropEvent::Pending { position }
                };
                self.outside.tell(window, event);
            }
            Over::Other(target) if entered => {
                self.over = found;
                self.outside.send(target, Message::Enter);
            }
            _ => {}
        }
        self.ask(at);
        if entered && let Over::Other(target) = &mut self.over {
            target.app = self.outside.app(target.deliver_to);
        }
    }

    fn ask(&mut self, at: PointerAt) {
        if let Over::Other(target) = self.over {
            self.question = Question::Asked(Instant::now());
            self.outside.send(target, Message::Position(at));
        }
    }

    fn leave(&mut self) {
        self.question = Question::Closed;
        self.held_back = None;
        match std::mem::replace(&mut self.over, Over::Nothing) {
            Over::Nothing => {}
            Over::Own(window, _) => self.outside.tell(window, FileDropEvent::Exited),
            Over::Other(target) => self.outside.send(target, Message::Leave),
        }
    }

    pub(super) fn cancel(&mut self) {
        self.leave();
        self.end_in_window();
    }

    pub(super) fn lost_its_button(&mut self) {
        if self.is_held() {
            self.cancel();
            self.enter(Stage::Settled, DROP_LIMIT);
        }
    }

    fn end_in_window(&mut self) {
        if let Some(window) = self.window.take() {
            self.outside.free_escape();
            self.outside.tell(window, FileDropEvent::Ended);
        }
    }

    fn enter(&mut self, stage: Stage, limit: Duration) {
        self.stage = stage;
        self.until = Instant::now() + limit;
    }

    pub(super) fn released(&mut self, at: PointerAt) {
        let at = self.in_turn(at);
        self.enter(Stage::Released(at), ANSWER_LIMIT);
        self.moved(at);
        if let Over::Own(window, position) = self.over {
            self.over = Over::Nothing;
            let event = FileDropEvent::Submit { position };
            self.outside.tell(window, event);
        }
        self.end_in_window();
        if !matches!(self.over, Over::Other(_)) || !self.outside.owns_the_selection() {
            self.give_up();
        }
    }

    fn give_up(&mut self) {
        self.leave();
        self.enter(Stage::Settled, DROP_LIMIT);
    }

    pub(super) fn answered(&mut self, from: xproto::Window, accepts: bool) -> Option<Instant> {
        let target = match &mut self.over {
            Over::Other(target) if target.window == from => target,
            _ => return None,
        };
        target.accepts = accepts;
        let now = matches!(self.question, Question::Asked(_)).then(Instant::now)?;
        self.question = Question::Answered(now);
        Some(now)
    }

    pub(super) fn takes_the_last_word(&mut self, answered: Instant) {
        if self.question != Question::Answered(answered) {
            return;
        }
        self.question = Question::Closed;
        match self.held_back.take() {
            Some(at) if self.is_held() => return self.follow(at),
            Some(at) => return self.ask(at),
            None => {}
        }
        let (Stage::Released(at), Over::Other(target)) = (self.stage, &mut self.over) else {
            return;
        };
        if target.accepts && self.outside.owns_the_selection() {
            self.outside.send(*target, Message::Drop(at.time));
            self.enter(Stage::Settled, DROP_LIMIT);
        } else if !target.accepts && target.asked_again < ASKS_AGAIN {
            target.asked_again += 1;
            self.ask(at);
        } else {
            self.give_up();
        }
    }

    pub(super) fn finished(&mut self, from: xproto::Window) {
        if self.stage == Stage::Settled && (from == x11rb::NONE || self.over.id() == Some(from)) {
            self.over = Over::Nothing;
        }
    }

    pub(super) fn time_left(&mut self) -> Option<Duration> {
        if self.is_held() {
            if let Question::Asked(since) = self.question
                && since.elapsed() >= PATIENCE
                && let Some(at) = self.held_back
            {
                self.follow(at);
            }
            return Some(CHECK_INTERVAL);
        }
        if self.stage != Stage::Settled && self.until <= Instant::now() {
            log::warn!("X11: a drop was given up because the app under it didn't answer");
            self.give_up();
        }
        self.until.checked_duration_since(Instant::now())
    }

    pub(super) fn make_way_in(&mut self, window: xproto::Window) {
        if matches!(self.stage, Stage::Released(_)) && self.over.id() == Some(window) {
            self.give_up();
        }
    }

    pub(super) fn lost_the_selection(&mut self, at: xproto::Timestamp) {
        self.lost_the_selection_at.get_or_insert(at);
        if matches!(self.stage, Stage::Released(_)) && !self.outside.owns_the_selection() {
            self.give_up();
        }
    }

    pub(super) fn is_held(&self) -> bool {
        self.stage == Stage::Held
    }

    fn is_offered_to(&self, app: App) -> bool {
        let settled_before = Instant::now() + DROP_LIMIT - ANSWER_LIMIT;
        let recent = self.stage != Stage::Settled || self.until > settled_before;
        matches!(self.over, Over::Other(target) if target.app == app)
            && (app.process.is_some() || recent)
    }
}

pub(super) fn drag_asked_for<O: Outside>(
    drags: &[FileDrag<O>],
    time: xproto::Timestamp,
    requestor: xproto::Window,
) -> Option<&FileDrag<O>> {
    if time != x11rb::CURRENT_TIME {
        let is_past = |at| is_since(at, time);
        let latest = drags.iter().rfind(|drag| is_past(drag.began));
        let latest = latest.filter(|drag| !drag.lost_the_selection_at.is_some_and(is_past));
        return latest.filter(|drag| matches!(drag.over, Over::Other(_)));
    }
    let app = drags.last()?.outside.app(requestor);
    let offered = || drags.iter().filter(|drag| drag.is_offered_to(app));
    let has_its_window =
        |drag: &&FileDrag<O>| drag.over.id().is_some_and(|id| drag.outside.exists(id));
    let newest = offered().last()?;
    only(offered()).or_else(|| {
        only(offered().filter(has_its_window)).filter(|drag| std::ptr::eq(*drag, newest))
    })
}

fn next_time(outside: &impl Outside) -> Option<xproto::Timestamp> {
    let not_yet = [outside.time_after(Duration::ZERO)?, x11rb::CURRENT_TIME];
    std::iter::repeat_with(|| outside.time_after(Duration::from_micros(100)))
        .take(ASKS_FOR_THE_TIME)
        .find(|time| time.is_none_or(|time| !not_yet.contains(&time)))?
}

fn is_since(start: xproto::Timestamp, time: xproto::Timestamp) -> bool {
    time.wrapping_sub(start) as i32 >= 0
}

fn only<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    found.next().filter(|_| found.next().is_none())
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        path::PathBuf,
        rc::Rc,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use gpui::{point, px};

    use super::*;
    use crate::linux::file_uri_list;

    #[test]
    fn positions_left_of_or_above_the_screens_origin_keep_their_halves_apart() {
        let position = PointerAt::of(&xinput::ButtonPressEvent {
            root_x: 7 << 16,
            root_y: -3 << 16,
            ..Default::default()
        });
        assert_eq!((position.x, position.y), (7, -3));
        assert_eq!(position.packed(), 0x0007_fffd);
    }

    #[test]
    fn a_file_list_escapes_its_paths_and_skips_those_without_an_address() {
        for (paths, expected) in [
            (&[][..], ""),
            (&["relative"], ""),
            (
                &["relative/path", "/tmp/absolute"],
                "file:///tmp/absolute\r\n",
            ),
            (
                &["/tmp/first", "/tmp/nested directory"],
                "file:///tmp/first\r\nfile:///tmp/nested%20directory\r\n",
            ),
            (
                &["/tmp/100% Übersicht 報告.pdf", "/tmp/two\r\nlines"],
                "file:///tmp/100%25%20%C3%9Cbersicht%20%E5%A0%B1%E5%91%8A.pdf\r\nfile:///tmp/two%0D%0Alines\r\n",
            ),
        ] {
            let entry = |path: &&str| (PathBuf::from(path), path.ends_with("directory"));
            let paths = gpui::FileDragPaths::new(paths.iter().map(entry));
            assert_eq!(file_uri_list(&paths), expected);
        }
    }

    const APP: xproto::Window = 1;
    const OTHER_APP: xproto::Window = 2;
    const OWN: xproto::Window = 3;
    const TO_ITS_PROXY: xproto::Window = 10;
    const ASKS_IN_THE_WALK: u32 = 1;

    #[derive(Clone, Copy, Debug)]
    enum Step {
        MoveTo(xproto::Window),
        Answer(xproto::Window, bool),
        AnswerAgain,
        StaySilent,
        Release,
        LoseTheRelease,
        Escape,
        PressAgain,
        FinishTheOldest,
        TenSecondsPass,
        RestartTheApp,
        CloseTheOldestsWindow,
        CloseTheNewestsWindow,
        AnotherProgramDrags,
        AnotherProgramIsDone,
        HearOfALoss,
        PauseEnds,
        TimeOut,
        DragBeforeArdiaReads,
        ReadTheGesture,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    enum Owner {
        #[default]
        Nobody,
        AnotherProgram,
        Drag(usize),
    }

    #[derive(Default)]
    struct Entered {
        window: xproto::Window,
        run: u32,
        dropped: bool,
        dropped_long_ago: bool,
    }

    struct Asked {
        app: xproto::Window,
        visit: u32,
        at: PointerAt,
        answer: Answer,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Answer {
        Open,
        MayChange(bool, u32, Option<Instant>),
        Final(bool),
        Never,
    }

    #[derive(Default)]
    struct Heard {
        number: usize,
        app: Option<Entered>,
        visits: u32,
        asked: Vec<Asked>,
        let_go_over: xproto::Window,
        window_closed: bool,
        own_entered: bool,
        pointer: Option<PointerAt>,
        began: Option<xproto::Timestamp>,
        lost_at: Option<xproto::Timestamp>,
        button_up: bool,
        gives_up_at: Option<Instant>,
        escape_freed: bool,
        ended: usize,
    }

    impl Heard {
        fn has_dropped(&self) -> bool {
            self.app.as_ref().is_some_and(|app| app.dropped)
        }

        fn last_answer(&self) -> Option<Answer> {
            let last = self.asked.last()?;
            (self.app.is_some() && last.visit == self.visits).then_some(last.answer)
        }

        fn waits(&self) -> bool {
            let is_final =
                |answer| matches!(answer, Answer::Final(_) | Answer::MayChange(.., None));
            self.last_answer().is_some_and(|answer| !is_final(answer))
        }

        fn asked_after_release(&self) -> usize {
            let there = |asked: &&Asked| self.button_up && Some(asked.at) == self.pointer;
            self.asked.iter().filter(there).count()
        }

        fn never_answers(&mut self, app: xproto::Window) {
            let is_open = |asked: &&mut Asked| asked.answer == Answer::Open && asked.app == app;
            let open = self.asked.iter_mut().filter(is_open);
            open.for_each(|asked| asked.answer = Answer::Never);
        }
    }

    #[derive(Default)]
    struct World {
        pointed_at: Cell<xproto::Window>,
        closed: Cell<u32>,
        looked_at: Cell<xproto::Window>,
        run: Cell<u32>,
        has_xres: bool,
        now: Cell<xproto::Timestamp>,
        owner: Cell<Owner>,
        owned_since: Cell<xproto::Timestamp>,
        others: RefCell<Vec<xproto::Timestamp>>,
        unheard_losses: RefCell<VecDeque<(usize, xproto::Timestamp)>>,
        asks: Cell<u32>,
        clock_stops_for: Cell<usize>,
        is_taken_during_the_wait: Cell<bool>,
    }

    impl World {
        fn time_passes(&self) -> xproto::Timestamp {
            self.now.set(self.now.get().wrapping_add(1));
            self.now.get()
        }

        fn is_taken(&self) -> bool {
            !matches!(self.owner.get(), Owner::Drag(_))
        }

        fn has_changed_since(&self, time: xproto::Timestamp) -> bool {
            (self.owned_since.get().wrapping_sub(time) as i32) > 0
        }

        fn set_owner(&self, owner: Owner, at: xproto::Timestamp) {
            self.owner.set(owner);
            self.owned_since.set(at);
        }

        fn under_the_pointer(&self) -> xproto::Window {
            let mut window = self.pointed_at.get();
            while self.closed.get() & 1 << window != 0 {
                window = if window == APP {
                    OTHER_APP
                } else {
                    x11rb::NONE
                };
            }
            window
        }
    }

    #[derive(Default)]
    struct Recorder(RefCell<Heard>, Rc<World>);

    fn place(at: PointerAt) -> Point<Pixels> {
        point(px((at.time % 100) as f32), px(0.))
    }

    impl Outside for Recorder {
        fn under(&self, at: PointerAt) -> Over {
            let newest = self.0.borrow().pointer;
            assert_eq!(Some(at), newest, "the newest place is looked at");
            let window = self.1.under_the_pointer();
            self.1.looked_at.set(window);
            match window {
                x11rb::NONE => Over::Nothing,
                OWN => Over::Own(OWN, place(at)),
                window => Over::Other(Target {
                    window,
                    deliver_to: window + TO_ITS_PROXY,
                    asked_again: ASKS_AGAIN - self.1.asks.get(),
                    ..Target::default()
                }),
            }
        }

        fn app(&self, window: xproto::Window) -> App {
            let ids = window - TO_ITS_PROXY;
            let run = if ids == APP { self.1.run.get() } else { 0 };
            App {
                ids,
                process: self.1.has_xres.then_some(run),
            }
        }

        fn exists(&self, _: xproto::Window) -> bool {
            !self.0.borrow().window_closed
        }

        fn takes_the_selection(&self, at: xproto::Timestamp) -> bool {
            assert_ne!(at, x11rb::CURRENT_TIME, "it says since when");
            let is_past = self.1.now.get().wrapping_sub(at) as i32 >= 0;
            assert!(is_past, "the server ignores a time that is still to come");
            let owner = Owner::Drag(self.0.borrow().number);
            if !self.1.has_changed_since(at) {
                self.1.set_owner(owner, at);
            }
            self.1.owner.get() == owner
        }

        fn owns_the_selection(&self) -> bool {
            !self.1.is_taken()
        }

        fn nobody_owns_the_selection(&self) -> bool {
            self.1.owner.get() == Owner::Nobody
        }

        fn time_after(&self, pause: Duration) -> Option<xproto::Timestamp> {
            if pause.is_zero() {
                return Some(self.1.now.get());
            }
            if self.1.is_taken_during_the_wait.take() {
                let now = self.1.time_passes();
                self.1.set_owner(Owner::AnotherProgram, now);
            }
            let stops_for = self.1.clock_stops_for.get();
            self.1.clock_stops_for.set(stops_for.saturating_sub(1));
            Some(match stops_for {
                0 => self.1.time_passes(),
                _ => self.1.now.get(),
            })
        }

        fn send(&self, target: Target, message: Message) {
            let heard = &mut *self.0.borrow_mut();
            assert!(
                !heard.button_up || message == Message::Leave || target.window == heard.let_go_over,
                "a file goes to the window it was let go over"
            );
            if message == Message::Enter {
                assert!(heard.app.is_none(), "one app at a time");
                assert_eq!(heard.ended, 0, "no app is entered after the end");
                heard.app = Some(Entered {
                    window: target.window,
                    run: self.1.run.get(),
                    ..Entered::default()
                });
                heard.visits += 1;
                heard.window_closed = false;
                return;
            }
            let waits = heard.waits();
            let app = heard.app.as_mut().expect("only an entered app hears more");
            assert_eq!(app.window, target.window);
            assert!(!app.dropped, "nothing follows a drop");
            match message {
                Message::Position(at) => {
                    assert!(!waits, "one question at a time");
                    assert!(
                        heard.button_up || !heard.window_closed,
                        "a closed window is asked nothing"
                    );
                    assert_eq!(Some(at), heard.pointer, "the newest position is sent");
                    heard.asked.push(Asked {
                        app: target.window,
                        visit: heard.visits,
                        at,
                        answer: Answer::Open,
                    });
                }
                Message::Drop(time) => {
                    assert!(heard.button_up, "a drop needs a release");
                    assert!(!self.1.is_taken(), "the app would ask another program");
                    assert_eq!(heard.pointer.map(|at| at.time), Some(time));
                    let last = heard
                        .asked
                        .last()
                        .map(|asked| (Some(asked.at), asked.answer));
                    assert_eq!(
                        last,
                        Some((heard.pointer, Answer::Final(true))),
                        "the app says yes to the place of the release itself"
                    );
                    app.dropped = true;
                }
                _ => heard.app = None,
            }
        }

        fn tell(&self, window: xproto::Window, event: FileDropEvent) {
            let heard = &mut *self.0.borrow_mut();
            assert_eq!(window, OWN);
            assert_eq!(heard.ended, 0, "the end is the last a window hears");
            if let FileDropEvent::Entered { position, .. }
            | FileDropEvent::Pending { position }
            | FileDropEvent::Submit { position } = event
            {
                assert_eq!(Some(position), heard.pointer.map(place));
            }
            match event {
                FileDropEvent::Ended => {
                    assert!(heard.escape_freed && !heard.own_entered);
                    heard.ended += 1;
                }
                event => {
                    let enters = matches!(event, FileDropEvent::Entered { .. });
                    assert_eq!(heard.own_entered, !enters);
                    heard.own_entered = matches!(
                        event,
                        FileDropEvent::Entered { .. } | FileDropEvent::Pending { .. }
                    );
                }
            }
        }

        fn free_escape(&self) {
            let heard = &mut *self.0.borrow_mut();
            assert!(!heard.escape_freed, "Escape is freed once");
            heard.escape_freed = true;
        }
    }

    type Drag = FileDrag<Recorder>;

    struct Walk {
        drags: Vec<Drag>,
        unread: VecDeque<[xproto::Timestamp; 2]>,
        world: Rc<World>,
        begun: usize,
        answers: u32,
    }

    impl Walk {
        fn new(has_xres: bool) -> Self {
            let mut walk = Self {
                drags: Vec::new(),
                unread: VecDeque::new(),
                world: Rc::new(World {
                    has_xres,
                    now: Cell::new(xproto::Timestamp::MAX - 3),
                    owned_since: Cell::new(xproto::Timestamp::MAX - 3),
                    asks: Cell::new(ASKS_IN_THE_WALK),
                    ..World::default()
                }),
                begun: 0,
                answers: 0,
            };
            walk.take(Step::PressAgain);
            walk
        }

        fn first_asked(&self, order: impl Fn(&Asked) -> Option<u32>) -> Option<(usize, usize)> {
            let mut first: Option<(u32, usize, usize)> = None;
            for (index, drag) in self.drags.iter().enumerate() {
                for (number, asked) in drag.outside.0.borrow().asked.iter().enumerate() {
                    let Some(order) = order(asked) else { continue };
                    if first.is_none_or(|(earliest, ..)| order < earliest) {
                        first = Some((order, index, number));
                    }
                }
            }
            first.map(|(_, index, number)| (index, number))
        }

        fn answers(&mut self, index: usize, number: usize, says: impl Fn(bool) -> bool) {
            self.answers += 1;
            let drag = &mut self.drags[index];
            let heard = drag.outside.0.borrow();
            let (from, earlier) = (heard.asked[number].app, heard.asked[number].answer);
            let (count, waits) = (heard.asked.len(), heard.waits());
            let yes = says(matches!(earlier, Answer::MayChange(true, ..)));
            drop(heard);
            let pause = drag.answered(from, yes);
            let heard = &mut *drag.outside.0.borrow_mut();
            assert_eq!(heard.asked.len(), count, "a second answer may still come");
            let is_the_open_one = waits && number + 1 == count && earlier == Answer::Open;
            assert!(
                pause.is_none() || is_the_open_one,
                "an answer speaks for its own question only"
            );
            heard.asked[number].answer = match earlier {
                Answer::MayChange(_, order, pause) => Answer::MayChange(yes, order, pause),
                _ => Answer::MayChange(yes, self.answers, pause),
            };
        }

        fn begins(&mut self, gesture: xproto::Timestamp) -> bool {
            self.lose_the_release();
            let heard = Heard {
                number: self.begun + 1,
                ..Heard::default()
            };
            let outside = Recorder(RefCell::new(heard), self.world.clone());
            let is_unknown = gesture == x11rb::CURRENT_TIME;
            let is_anothers = self.world.owner.get() == Owner::AnotherProgram
                && (is_unknown || self.world.has_changed_since(gesture));
            let asked_at = self.world.now.get();
            let (paths, last) = (ExternalPaths::default(), self.drags.last());
            let drag = Drag::new(outside, OWN, paths, gesture, last);
            assert_eq!(
                drag.is_none(),
                is_anothers,
                "only a program that took the selection after the gesture keeps a drag from starting"
            );
            let Some(drag) = drag else {
                let now = self.world.now.get();
                assert_eq!(now, asked_at, "a drag that can't start waits for nothing");
                return false;
            };
            self.begun += 1;
            drag.outside.0.borrow_mut().began = Some(self.world.owned_since.get());
            self.drags.push(drag);
            true
        }

        fn point_at(&mut self, act: impl FnOnce(&mut Drag, PointerAt)) -> bool {
            let time = self.world.time_passes();
            self.point_at_time(time, act)
        }

        fn point_at_time(
            &mut self,
            time: xproto::Timestamp,
            act: impl FnOnce(&mut Drag, PointerAt),
        ) -> bool {
            let (root, x, y) = (9, time as i16, 0);
            let at = PointerAt { root, x, y, time };
            let held = self.drags.last_mut().filter(|drag| drag.is_held());
            let Some(drag) = held else { return false };
            let mut heard = drag.outside.0.borrow_mut();
            let goes_on = heard.ended == 0;
            if goes_on {
                let began = heard.began.expect("a drag has a beginning");
                let latest = heard.pointer.map_or(began, |at| at.time);
                let is_older = (latest.wrapping_sub(time) as i32) > 0;
                let is_unknown = time == x11rb::CURRENT_TIME;
                let time = if is_older || is_unknown { latest } else { time };
                heard.pointer = Some(PointerAt { time, ..at });
            }
            drop(heard);
            act(drag, at);
            goes_on
        }

        fn earlier_drags_make_way(&mut self) {
            let window = self.world.looked_at.take();
            let Some((_, earlier)) = self.drags.split_last_mut() else {
                return;
            };
            for drag in earlier {
                let its_app = |drag: &Drag| {
                    let heard = drag.outside.0.borrow();
                    heard.app.as_ref().map(|app| (app.window, app.dropped))
                };
                let stays = |app: &(xproto::Window, bool)| app.1 || app.0 != window;
                let expected = its_app(drag).filter(stays);
                drag.make_way_in(window);
                assert_eq!(its_app(drag), expected, "an app hears one drag at a time");
            }
        }

        fn let_go_at(&mut self, time: xproto::Timestamp) -> bool {
            let taken = self.world.is_taken();
            let window = self.world.under_the_pointer();
            self.point_at_time(time, |drag, at| {
                drag.outside.0.borrow_mut().button_up = true;
                drag.outside.0.borrow_mut().let_go_over = window;
                drag.released(at);
                let heard = &mut *drag.outside.0.borrow_mut();
                heard.gives_up_at = Some(drag.until);
                let waits = heard.app.is_some();
                assert!(!taken || !waits, "no answer can bring a drop");
            })
        }

        fn lose_the_release(&mut self) -> bool {
            self.drags.last_mut().is_some_and(|drag| {
                let was_up = std::mem::replace(&mut drag.outside.0.borrow_mut().button_up, true);
                drag.lost_its_button();
                !was_up
            })
        }

        fn take(&mut self, step: Step) -> bool {
            let did_something = self.act(step);
            self.earlier_drags_make_way();
            did_something
        }

        fn act(&mut self, step: Step) -> bool {
            let beside_a_newer_drag = self.drags.len() > 1;
            let is_the_users = matches!(
                step,
                Step::MoveTo(_)
                    | Step::Release
                    | Step::LoseTheRelease
                    | Step::Escape
                    | Step::PressAgain
            );
            if is_the_users && !self.unread.is_empty() {
                return false;
            }
            match step {
                Step::MoveTo(window) => {
                    self.world.pointed_at.set(window);
                    self.point_at(|drag, at| drag.moved(at))
                }
                Step::Release => {
                    let now = self.world.time_passes();
                    self.let_go_at(now)
                }
                Step::LoseTheRelease => self.lose_the_release(),
                Step::PressAgain => {
                    let now = self.world.time_passes();
                    self.begins(now)
                }
                Step::DragBeforeArdiaReads => {
                    let times = [(); 2].map(|_| self.world.time_passes());
                    self.unread.push_back(times);
                    true
                }
                Step::ReadTheGesture => {
                    let Some([gesture, let_go]) = self.unread.pop_front() else {
                        return false;
                    };
                    let begins = self.begins(gesture);
                    if begins {
                        self.point_at_time(gesture, |drag, at| drag.moved(at));
                    }
                    if begins && !self.unread.is_empty() {
                        self.let_go_at(let_go);
                    }
                    begins
                }
                Step::Escape => {
                    let held = self.drags.last_mut().filter(|drag| drag.is_held());
                    held.is_some_and(|drag| {
                        let went_on = drag.outside.0.borrow().ended == 0;
                        drag.cancel();
                        assert_eq!(drag.outside.0.borrow().ended, 1);
                        went_on
                    })
                }
                Step::Answer(from, yes) => {
                    let is_open = |asked: &Asked| asked.app == from && asked.answer == Answer::Open;
                    let open = self.first_asked(|asked| is_open(asked).then_some(0));
                    open.is_some_and(|(index, number)| {
                        self.answers(index, number, |_| yes);
                        true
                    })
                }
                Step::AnswerAgain => {
                    let latest = self.first_asked(|asked| match asked.answer {
                        Answer::MayChange(_, order, _) => Some(u32::MAX - order),
                        _ => None,
                    });
                    latest.is_some_and(|(index, number)| {
                        self.answers(index, number, |said| !said);
                        true
                    })
                }
                Step::StaySilent => self.drags.last_mut().is_some_and(|drag| {
                    let its_app = |drag: &Drag| {
                        let heard = drag.outside.0.borrow();
                        let answer = heard.last_answer();
                        let is_silent = matches!(answer, Some(Answer::Open | Answer::Never));
                        let app = heard.app.as_ref().map(|app| app.window);
                        app.filter(|_| is_silent && drag.is_held())
                    };
                    let has_moved = |heard: &Heard| {
                        let last = heard.asked.last().map(|asked| asked.at);
                        last != heard.pointer
                    };
                    let before = its_app(drag);
                    let has_moved = has_moved(&drag.outside.0.borrow());
                    let asked = drag.question;
                    if let Question::Asked(since) = &mut drag.question {
                        *since -= PATIENCE;
                    }
                    drag.time_left();
                    if its_app(drag) == before {
                        drag.question = asked;
                    }
                    let left = before.filter(|_| its_app(drag) != before);
                    let under = self.world.under_the_pointer();
                    let is_elsewhere = before.is_some_and(|app| app != under);
                    assert_eq!(
                        left.is_some(),
                        is_elsewhere && has_moved,
                        "a silent app is waited for while the pointer is over it"
                    );
                    left.inspect(|app| drag.outside.0.borrow_mut().never_answers(*app))
                        .is_some()
                }),
                Step::FinishTheOldest => self.drags.first_mut().is_some_and(|drag| {
                    let done = |app: &mut Entered| app.window == APP && app.dropped;
                    let finished = drag.outside.0.borrow_mut().app.take_if(done).is_some();
                    drag.finished(APP);
                    finished && beside_a_newer_drag
                }),
                Step::TenSecondsPass => self.drags.first_mut().is_some_and(|drag| {
                    let mut heard = drag.outside.0.borrow_mut();
                    let dropped = |app: &&mut Entered| app.dropped && !app.dropped_long_ago;
                    let ages = heard.app.as_mut().filter(dropped);
                    ages.is_some_and(|app| {
                        app.dropped_long_ago = true;
                        drag.until -= ANSWER_LIMIT;
                        true
                    })
                }),
                Step::RestartTheApp => {
                    let restarts = self.world.pointed_at.get() != APP
                        && self.drags.last().is_none_or(|drag| {
                            let heard = drag.outside.0.borrow();
                            let is_in = heard.app.as_ref().is_some_and(|app| app.window == APP);
                            !drag.is_held() || !is_in
                        });
                    if restarts {
                        self.world.run.set(self.world.run.get() + 1);
                        self.world.closed.set(self.world.closed.get() & !(1 << APP));
                        for drag in &self.drags {
                            drag.outside.0.borrow_mut().never_answers(APP);
                        }
                    }
                    restarts
                }
                Step::CloseTheOldestsWindow => self.drags.first().is_some_and(|drag| {
                    let heard = &mut *drag.outside.0.borrow_mut();
                    let closes = heard.has_dropped() && !heard.window_closed;
                    heard.window_closed |= closes;
                    closes && beside_a_newer_drag
                }),
                Step::CloseTheNewestsWindow => self.drags.last().is_some_and(|drag| {
                    let heard = &mut *drag.outside.0.borrow_mut();
                    let app = heard.app.as_ref().map(|app| app.window);
                    let Some(app) = app.filter(|_| !heard.window_closed) else {
                        return false;
                    };
                    heard.window_closed = true;
                    heard.never_answers(app);
                    if !heard.button_up {
                        let closed = &self.world.closed;
                        closed.set(closed.get() | 1 << app);
                    }
                    !heard.button_up || beside_a_newer_drag
                }),
                Step::AnotherProgramDrags => {
                    let owner = self.world.owner.get();
                    if owner == Owner::AnotherProgram {
                        return false;
                    }
                    let now = self.world.time_passes();
                    self.world.set_owner(Owner::AnotherProgram, now);
                    self.world.others.borrow_mut().push(now);
                    if let Owner::Drag(loser) = owner {
                        let mut losses = self.world.unheard_losses.borrow_mut();
                        losses.push_back((loser, now));
                    }
                    true
                }
                Step::AnotherProgramIsDone => {
                    let is_its = self.world.owner.get() == Owner::AnotherProgram;
                    if is_its {
                        let now = self.world.time_passes();
                        self.world.set_owner(Owner::Nobody, now);
                    }
                    is_its
                }
                Step::HearOfALoss => {
                    let loss = self.world.unheard_losses.borrow_mut().pop_front();
                    let Some((loser, taken_at)) = loss else {
                        return false;
                    };
                    let taken = self.world.is_taken();
                    let had_begun = |drag: &&mut Drag| drag.outside.0.borrow().number <= loser;
                    for drag in self.drags.iter_mut().filter(had_begun) {
                        let its_app = |drag: &Drag| {
                            let heard = drag.outside.0.borrow();
                            heard.app.as_ref().map(|app| (app.window, app.dropped))
                        };
                        let is_held = drag.is_held();
                        let stays = |app: &(_, bool)| !taken || is_held || app.1;
                        let expected = its_app(drag).filter(stays);
                        let lost_at = drag.outside.0.borrow().lost_at.or(Some(taken_at));
                        drag.outside.0.borrow_mut().lost_at = lost_at;
                        drag.lost_the_selection(taken_at);
                        assert_eq!(its_app(drag), expected, "only a lost drop is left");
                    }
                    true
                }
                Step::PauseEnds => loop {
                    let oldest = self.first_asked(|asked| match asked.answer {
                        Answer::MayChange(_, order, _) => Some(order),
                        _ => None,
                    });
                    let Some((index, number)) = oldest else {
                        break false;
                    };
                    let drag = &mut self.drags[index];
                    let answer = drag.outside.0.borrow().asked[number].answer;
                    let Answer::MayChange(yes, _, pause) = answer else {
                        unreachable!()
                    };
                    drag.outside.0.borrow_mut().asked[number].answer = Answer::Final(yes);
                    let Some(pause) = pause else { continue };
                    let state = |drag: &Drag| {
                        let heard = drag.outside.0.borrow();
                        let last = heard.last_answer()?;
                        Some((heard.asked_after_release(), heard.has_dropped(), last))
                    };
                    let expected = state(drag).and_then(|(asked, dropped, last)| match last {
                        _ if drag.is_held() || dropped || last != Answer::Final(yes) => {
                            Some((asked, dropped))
                        }
                        _ if asked == 0 => Some((1, false)),
                        _ if yes => (!self.world.is_taken()).then_some((asked, true)),
                        _ => {
                            (asked <= self.world.asks.get() as usize).then_some((asked + 1, false))
                        }
                    });
                    drag.takes_the_last_word(pause);
                    let state = state(drag).map(|(asked, dropped, _)| (asked, dropped));
                    assert!(
                        drag.is_held() || state == expected,
                        "the last word counts: {state:?}, not {expected:?}"
                    );
                    break true;
                },
                Step::TimeOut => {
                    let before = self.drags.len();
                    self.drags.retain_mut(|drag| {
                        drag.until = Instant::now() - CHECK_INTERVAL;
                        drag.time_left().is_some()
                    });
                    self.drags.len() < before
                }
            }
        }

        fn check(&self) {
            let offers = |drag: &Drag| drag.outside.0.borrow().app.is_some();
            let asked = |time, app| {
                drag_asked_for(&self.drags, time, app + TO_ITS_PROXY).map(std::ptr::from_ref)
            };
            for (index, drag) in self.drags.iter().enumerate() {
                let heard = drag.outside.0.borrow();
                assert_eq!(drag.is_held(), !heard.button_up);
                assert!(
                    drag.is_held() || heard.ended == 1,
                    "a release ends the drag"
                );
                assert_eq!(heard.escape_freed, heard.ended == 1);
                let waits_or_dropped = heard.app.is_none() || heard.has_dropped() || heard.waits();
                assert!(
                    heard.ended == 0 || waits_or_dropped,
                    "an app that refuses is left"
                );
                let asked_there = heard.asked_after_release();
                assert!(
                    asked_there <= 1 + self.world.asks.get() as usize,
                    "each question counts"
                );
                if heard.ended == 0 && heard.pointer.is_some() && !heard.waits() {
                    let app = heard.app.as_ref().map(|app| app.window);
                    let own = heard.own_entered.then_some(OWN);
                    let over = app.or(own).unwrap_or(x11rb::NONE);
                    let rests_on_a_closed_window = app.is_some() && heard.window_closed;
                    assert!(
                        over == self.world.under_the_pointer() || rests_on_a_closed_window,
                        "it follows the pointer"
                    );
                    let last = heard.asked.last().map(|asked| asked.at);
                    assert!(
                        app.is_none() || last == heard.pointer,
                        "no place is forgotten"
                    );
                }
                if let Stage::Released(_) = drag.stage {
                    let waits_for = heard.app.as_ref().map(|app| app.window);
                    assert_eq!(waits_for, Some(heard.let_go_over), "it waits for its app");
                    assert_eq!(Some(drag.until), heard.gives_up_at, "one limit for all");
                    assert_eq!(drag.held_back.is_some(), asked_there == 0);
                }
                assert!(index + 1 == self.drags.len() || !drag.is_held());
                let its_own = offers(drag).then_some(std::ptr::from_ref(drag));
                let ends = heard.lost_at;
                for time in heard
                    .began
                    .into_iter()
                    .chain(heard.pointer.map(|at| at.time))
                    .chain(ends)
                {
                    let is_ours = ends.is_none_or(|ends| (ends.wrapping_sub(time) as i32) > 0);
                    assert_eq!(
                        asked(time, OWN),
                        its_own.filter(|_| is_ours),
                        "a request gets its own drag's files"
                    );
                }
            }
            let unheard = self.world.unheard_losses.borrow();
            for time in self.world.others.borrow().iter() {
                let is_later = |(_, lost_at): &(_, u32)| !is_since(*lost_at, *time);
                let is_heard = unheard.iter().all(is_later);
                assert!(
                    !is_heard || asked(*time, OWN).is_none(),
                    "a request for another program's drag gets none of our files"
                );
            }
            for app in [APP, OTHER_APP] {
                let is_its = |drag: &&Drag| {
                    let heard = drag.outside.0.borrow();
                    heard.app.as_ref().is_some_and(|heard| {
                        let runs_on = app != APP || heard.run == self.world.run.get();
                        let is_known = if self.world.has_xres {
                            runs_on
                        } else {
                            !heard.dropped_long_ago
                        };
                        heard.window == app && is_known
                    })
                };
                let mut earlier: Vec<_> = self.drags.iter().filter(is_its).collect();
                let is_closed = |drag: &&Drag| drag.outside.0.borrow().window_closed;
                let newest = earlier.pop().filter(|newest| {
                    let is_open = !is_closed(newest);
                    earlier.is_empty() || is_open && earlier.iter().all(is_closed)
                });
                let given = asked(x11rb::CURRENT_TIME, app);
                assert_eq!(given, newest.map(std::ptr::from_ref));
                let Some(given) = given else { continue };
                for asked_for in self.drags.iter().filter(is_its) {
                    let its = std::ptr::from_ref(asked_for);
                    let closed_before = is_closed(&asked_for) && its < given;
                    let heard = asked_for.outside.0.borrow();
                    let is_a_known_limit = heard.has_dropped() && closed_before;
                    assert!(its == given || is_a_known_limit, "another drag's files");
                }
            }
        }
    }

    #[test]
    fn every_short_sequence_ends_once_and_drops_only_on_a_yes() {
        const STEPS: [Step; 25] = [
            Step::MoveTo(APP),
            Step::MoveTo(OTHER_APP),
            Step::MoveTo(OWN),
            Step::MoveTo(x11rb::NONE),
            Step::Answer(APP, true),
            Step::Answer(APP, false),
            Step::Answer(OTHER_APP, true),
            Step::AnswerAgain,
            Step::StaySilent,
            Step::Release,
            Step::LoseTheRelease,
            Step::Escape,
            Step::PressAgain,
            Step::FinishTheOldest,
            Step::TenSecondsPass,
            Step::RestartTheApp,
            Step::CloseTheOldestsWindow,
            Step::CloseTheNewestsWindow,
            Step::AnotherProgramDrags,
            Step::HearOfALoss,
            Step::PauseEnds,
            Step::TimeOut,
            Step::AnotherProgramIsDone,
            Step::DragBeforeArdiaReads,
            Step::ReadTheGesture,
        ];
        const WITHOUT_LAG: usize = 22;
        const LAGS: [Step; 3] = [
            Step::MoveTo(APP),
            Step::DragBeforeArdiaReads,
            Step::AnotherProgramDrags,
        ];
        const LAGS_BEHIND_TWO_DRAGS: [Step; 5] = [
            Step::MoveTo(APP),
            Step::DragBeforeArdiaReads,
            Step::DragBeforeArdiaReads,
            Step::AnotherProgramDrags,
            Step::AnotherProgramIsDone,
        ];
        const DROPPED_BEFORE: [Step; 8] = [
            Step::MoveTo(APP),
            Step::Release,
            Step::Answer(APP, true),
            Step::PauseEnds,
            Step::Answer(APP, true),
            Step::PauseEnds,
            Step::PressAgain,
            Step::MoveTo(APP),
        ];
        const LET_GO_BEFORE_THE_ANSWER: [Step; 3] =
            [Step::MoveTo(APP), Step::Release, Step::Answer(APP, false)];
        const ASKED_AGAIN: [Step; 6] = [
            Step::MoveTo(APP),
            Step::Answer(APP, false),
            Step::PauseEnds,
            Step::Release,
            Step::Answer(APP, false),
            Step::PauseEnds,
        ];
        const ANSWERED_TWICE_WHILE_HELD: [Step; 4] = [
            Step::MoveTo(APP),
            Step::MoveTo(APP),
            Step::Answer(APP, false),
            Step::AnswerAgain,
        ];
        const BACK_BEFORE_THE_ANSWER: [Step; 4] = [
            Step::MoveTo(APP),
            Step::MoveTo(x11rb::NONE),
            Step::MoveTo(APP),
            Step::Release,
        ];
        const DEPTH: u32 = 5;
        let acted = STEPS.map(|_| AtomicUsize::new(0));
        let walk_from = |earlier: &[Step], first: usize, depth: u32, has_xres: bool| {
            let mut did = STEPS.map(|_| 0);
            let steps = if depth == DEPTH {
                WITHOUT_LAG
            } else {
                STEPS.len()
            };
            for sequence in 0..steps.pow(depth - 1) {
                let mut trail = Trail(earlier.to_vec());
                let mut walk = Walk::new(has_xres);
                for step in earlier {
                    assert!(walk.take(*step), "each earlier step does something");
                    if sequence == 0 {
                        walk.check();
                    }
                }
                let has_dropped = walk.drags[0].outside.0.borrow().has_dropped();
                assert_eq!(has_dropped, earlier.len() == DROPPED_BEFORE.len());
                let (mut step, mut later) = (first, sequence);
                for _ in 0..depth {
                    trail.0.push(STEPS[step]);
                    did[step] += usize::from(walk.take(STEPS[step]));
                    let first_time_here = later == 0;
                    if first_time_here {
                        walk.check();
                    }
                    (step, later) = (later % steps, later / steps);
                }
                walk.unread.clear();
                for step in [Step::LoseTheRelease, Step::TimeOut, Step::TimeOut] {
                    walk.take(step);
                    walk.check();
                }
                assert!(walk.drags.is_empty(), "nothing is kept for good");
            }
            for (acted, did) in acted.iter().zip(did) {
                acted.fetch_add(did, Ordering::Relaxed);
            }
        };
        std::thread::scope(|scope| {
            let walk_from = &walk_from;
            for first in 0..WITHOUT_LAG {
                scope.spawn(move || walk_from(&[], first, DEPTH, true));
                scope.spawn(move || walk_from(&DROPPED_BEFORE, first, DEPTH, true));
                scope.spawn(move || walk_from(&ASKED_AGAIN, first, DEPTH, true));
            }
            for first in 0..STEPS.len() {
                scope.spawn(move || walk_from(&[], first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&LAGS, first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&LAGS_BEHIND_TWO_DRAGS, first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&DROPPED_BEFORE, first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&DROPPED_BEFORE, first, DEPTH - 1, false));
                scope.spawn(move || walk_from(&LET_GO_BEFORE_THE_ANSWER, first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&ANSWERED_TWICE_WHILE_HELD, first, DEPTH - 1, true));
                scope.spawn(move || walk_from(&BACK_BEFORE_THE_ANSWER, first, DEPTH - 1, true));
            }
        });
        for (step, times) in STEPS.iter().zip(&acted) {
            let times = times.load(Ordering::Relaxed);
            println!("{step:?} did something {times} times");
            assert!(times > 0, "{step:?} never does anything");
        }
    }

    #[test]
    fn the_last_word_to_the_release_decides_after_a_while_of_asking() {
        let booleans = [false, true];
        for (yes_on_the_way, answers_twice, yes_at) in booleans.into_iter().flat_map(|way| {
            booleans
                .into_iter()
                .flat_map(move |twice| [0, 1, 5, 25, 26].map(|at| (way, twice, at)))
        }) {
            let mut walk = Walk::new(true);
            walk.world.asks.set(ASKS_AGAIN);
            let on_the_way = Step::Answer(APP, yes_on_the_way);
            for step in [
                Step::MoveTo(APP),
                on_the_way,
                Step::Release,
                Step::PauseEnds,
            ] {
                assert!(walk.take(step), "each earlier step does something");
            }
            let gives_up_at = walk.drags[0].until;
            assert!(gives_up_at <= Instant::now() + Duration::from_secs(10));
            let mut asked_again = 0;
            loop {
                let last_word = asked_again == yes_at;
                assert!(walk.take(Step::Answer(APP, last_word != answers_twice)));
                if answers_twice {
                    assert!(walk.take(Step::AnswerAgain));
                }
                assert!(walk.take(Step::PauseEnds));
                if !walk.drags[0].outside.0.borrow().waits() {
                    break;
                }
                asked_again += 1;
            }
            assert_eq!(asked_again, yes_at.min(25));
            let heard = walk.drags[0].outside.0.borrow();
            assert_eq!(heard.has_dropped(), yes_at <= 25);
            assert_eq!(heard.app.is_some(), heard.has_dropped(), "a no is left");
            drop(heard);
            let left = walk.drags[0].time_left().map(|left| left.as_secs());
            assert!(matches!(left, Some(590..=600)), "the window stays");
        }
    }

    #[test]
    fn a_time_from_any_other_programs_drag_gets_none_of_our_files() {
        const DROPS_IT: [Step; 6] = [
            Step::MoveTo(APP),
            Step::Release,
            Step::Answer(APP, true),
            Step::PauseEnds,
            Step::Answer(APP, true),
            Step::PauseEnds,
        ];
        let (takes_it, hears) = (Step::AnotherProgramDrags, Step::HearOfALoss);
        for order in [
            [takes_it, hears, Step::PressAgain, takes_it, hears],
            [takes_it, Step::PressAgain, hears, takes_it, hears],
            [takes_it, Step::PressAgain, takes_it, hears, hears],
        ] {
            let mut walk = Walk::new(true);
            let once_more = [Step::PressAgain].into_iter().chain(DROPS_IT);
            for step in DROPS_IT.into_iter().chain(order).chain(once_more) {
                assert!(walk.take(step), "{step:?} does something in {order:?}");
                walk.check();
            }
            let has_dropped = |drag: &Drag| drag.outside.0.borrow().has_dropped();
            let dropped = walk.drags.iter().map(has_dropped);
            assert_eq!(dropped.collect::<Vec<_>>(), [true, false, true]);
        }
        let mut walk = Walk::new(true);
        let all_late = [takes_it, Step::PressAgain, Step::MoveTo(APP)].repeat(2);
        for step in DROPS_IT.into_iter().chain(all_late).chain([hears; 2]) {
            assert!(walk.take(step), "each step does something");
        }
        walk.check();
    }

    #[test]
    fn a_drag_read_late_gets_no_time_of_another_programs() {
        for its_drag_is_over in [false, true] {
            let mut walk = Walk::new(true);
            walk.take(Step::MoveTo(APP));
            walk.take(Step::DragBeforeArdiaReads);
            walk.take(Step::AnotherProgramDrags);
            let its_time = walk.world.now.get();
            if its_drag_is_over {
                walk.take(Step::AnotherProgramIsDone);
            }
            assert_eq!(walk.take(Step::ReadTheGesture), its_drag_is_over);
            walk.check();
            let gets_ours = drag_asked_for(&walk.drags, its_time, APP + TO_ITS_PROXY).is_some();
            assert!(!gets_ours, "its time belongs to the other program");
            let owner = walk.world.owner.get();
            assert_eq!(owner == Owner::AnotherProgram, !its_drag_is_over);
        }
    }

    #[test]
    fn two_drags_never_share_a_time() {
        for another_drags_between in [false, true] {
            let mut walk = Walk::new(true);
            for step in [Step::MoveTo(APP), Step::Release] {
                assert!(walk.take(step), "each step does something");
            }
            let let_go = walk.world.now.get();
            if another_drags_between {
                walk.world.set_owner(Owner::AnotherProgram, let_go);
            }
            assert!(walk.begins(let_go), "a drag in the same instant begins");
            let [older, newer] = &walk.drags[..] else {
                panic!("the older drag waits for its app");
            };
            assert!(!is_since(newer.began, older.latest));
            let asked_for = drag_asked_for(&walk.drags, let_go, APP + TO_ITS_PROXY);
            assert!(asked_for.is_some_and(|drag| std::ptr::eq(drag, older)));
        }
    }

    #[test]
    fn a_late_drag_starts_only_if_the_clock_goes_on_and_the_selection_stays_free() {
        for (clock_stops_for, is_taken_during_the_wait, starts) in [
            (0, false, true),
            (ASKS_FOR_THE_TIME - 1, false, true),
            (ASKS_FOR_THE_TIME, false, false),
            (0, true, false),
        ] {
            let world = Rc::new(World::default());
            let gesture = world.time_passes();
            let its_end = world.time_passes();
            world.set_owner(Owner::Nobody, its_end);
            world.clock_stops_for.set(clock_stops_for);
            world.is_taken_during_the_wait.set(is_taken_during_the_wait);
            let outside = Recorder(RefCell::default(), world.clone());
            let drag = Drag::new(outside, OWN, ExternalPaths::default(), gesture, None);
            assert_eq!(
                drag.is_some(),
                starts,
                "{clock_stops_for} questions in vain"
            );
            let owner = match (starts, is_taken_during_the_wait) {
                (true, _) => Owner::Drag(0),
                (_, true) => Owner::AnotherProgram,
                _ => Owner::Nobody,
            };
            assert_eq!(world.owner.get(), owner);
        }
    }

    struct Trail(Vec<Step>);

    impl Drop for Trail {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!("after {:?}", self.0);
            }
        }
    }
}
