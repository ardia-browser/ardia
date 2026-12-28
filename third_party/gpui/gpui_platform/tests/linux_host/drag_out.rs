use super::*;
use gpui::{
    AnyWindowHandle, ExternalDragPayload, ExternalItems, ExternalPaths, FileDragPaths,
    FileDropEvent, StatefulInteractiveElement as _,
};
use raw_window_handle::HasWindowHandle as _;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicI64, Ordering},
};

const FILE: &str = "/tmp/100% Übersicht 報告.pdf";
const FILE_URI: &str = "file:///tmp/100%25%20%C3%9Cbersicht%20%E5%A0%B1%E5%91%8A.pdf\r\n";
const NEWER_FILE: &str = "/tmp/newer.txt";
const NEWER_FILE_URI: &str = "file:///tmp/newer.txt\r\n";
const SOURCE: [i32; 4] = [100, 100, 400, 300];
const BELOW_SOURCE: [i32; 4] = [100, 500, 300, 200];
const INSIDE_SOURCE: (i16, i16) = (300, 200);
const BESIDE_SOURCE: (i16, i16) = (50, 50);
const RECEIVER: (i16, i16) = (700, 100);
const OVER_RECEIVER: (i16, i16) = (750, 150);
const SECOND_RECEIVER: (i16, i16) = (700, 500);
const OVER_SECOND_RECEIVER: (i16, i16) = (750, 550);
const OVER_NOTHING: (i16, i16) = (1200, 900);
const CHECK_INTERVAL: Duration = Duration::from_millis(250);
const A_BUSY_APPS_ANSWER: Duration = Duration::from_millis(2500);
const A_KEY_REPEATS: Duration = Duration::from_millis(1200);
const A_SECOND_ANSWER_COUNTS: Duration = Duration::from_millis(20);
const ASKING_AGAIN: Duration = Duration::from_millis(25 * 20);

#[derive(Clone, Copy, PartialEq)]
enum Manner {
    Accepts,
    Answers(Option<&'static [u8]>),
    RefusesElsewhere(usize),
    Refuses,
    AnswersInTurn(&'static [bool]),
    Silent,
    Stalls,
}

type Answer = Option<(xproto::Atom, xproto::GetPropertyReply)>;

struct Receiver<'a> {
    host: &'a PollLoop,
    xcb: RustConnection,
    window: xproto::Window,
    own_window: xproto::Window,
    _outer: Option<RustConnection>,
    manner: Manner,
    asks_at_once: bool,
    asked: [u32; 3],
    answer: Option<Answer>,
    heard: Vec<&'static str>,
    source: xproto::Window,
    last_position: (i16, i16),
    asked_there: usize,
    version: u32,
    moved_at: xproto::Timestamp,
    dropped_at: xproto::Timestamp,
}

impl<'a> Receiver<'a> {
    fn new(host: &'a PollLoop, manner: Manner, version: u32) -> Self {
        let (xcb, _) = x11rb::connect(None).expect("a receiving X client");
        let root = pointers_root(&xcb);
        let frame = child_window(&xcb, root, RECEIVER, 200);
        let window = child_window(&xcb, frame, (10, 30), 160);
        child_window(&xcb, window, (0, 0), 160);
        set_u32(&xcb, window, b"XdndAware", xproto::AtomEnum::ATOM, version);
        xcb.sync().unwrap();
        Self::on(host, xcb, window, manner)
    }

    fn second(host: &'a PollLoop, manner: Manner) -> Self {
        let (xcb, _) = x11rb::connect(None).expect("a second receiving X client");
        let window = child_window(&xcb, pointers_root(&xcb), SECOND_RECEIVER, 160);
        set_u32(&xcb, window, b"XdndAware", xproto::AtomEnum::ATOM, 5);
        xcb.sync().unwrap();
        Self::on(host, xcb, window, manner)
    }

    fn behind_a_proxy(host: &'a PollLoop) -> Self {
        let outer = Self::new(host, Manner::Accepts, 5);
        let aware = atom(&outer.xcb, b"XdndAware");
        outer.xcb.delete_property(outer.window, aware).unwrap();
        let (xcb, _) = x11rb::connect(None).expect("the proxy's X client");
        let proxy = child_window(&xcb, pointers_root(&xcb), (-50, -50), 10);
        for window in [outer.window, proxy] {
            let kind = xproto::AtomEnum::WINDOW;
            set_u32(&outer.xcb, window, b"XdndProxy", kind, proxy);
        }
        set_u32(&xcb, proxy, b"XdndAware", xproto::AtomEnum::ATOM, 5);
        outer.xcb.sync().unwrap();
        xcb.sync().unwrap();
        Self {
            own_window: proxy,
            _outer: Some(outer.xcb),
            ..Self::on(host, xcb, outer.window, Manner::Accepts)
        }
    }

    fn with_a_stale_proxy(host: &'a PollLoop) -> Self {
        let receiver = Self::new(host, Manner::Accepts, 5);
        let xcb = &receiver.xcb;
        let stale = child_window(xcb, pointers_root(xcb), (-50, -50), 10);
        let kind = xproto::AtomEnum::WINDOW;
        set_u32(xcb, receiver.window, b"XdndProxy", kind, stale);
        xcb.sync().unwrap();
        receiver
    }

    fn on(host: &'a PollLoop, xcb: RustConnection, window: xproto::Window, manner: Manner) -> Self {
        Self {
            host,
            xcb,
            window,
            own_window: window,
            _outer: None,
            manner,
            asks_at_once: false,
            asked: [0; 3],
            answer: None,
            heard: Vec::new(),
            source: x11rb::NONE,
            last_position: (0, 0),
            asked_there: 0,
            version: 0,
            moved_at: 0,
            dropped_at: 0,
        }
    }

    fn tell(&self, source: xproto::Window, kind: &[u8], flags: u32) {
        let action = match self.manner {
            Manner::Answers(action) => action.map_or(x11rb::NONE, |name| atom(&self.xcb, name)),
            _ => atom(&self.xcb, b"XdndActionCopy"),
        };
        let data = [self.window, flags, 0, 0, action];
        let message = xproto::ClientMessageEvent::new(32, source, atom(&self.xcb, kind), data);
        self.xcb
            .send_event(false, source, xproto::EventMask::NO_EVENT, message)
            .unwrap()
            .check()
            .expect("a drag's window outlives it, since a late answer to none ends most apps");
    }

    fn listen(&mut self) {
        while let Some(event) = self.xcb.poll_for_event().unwrap() {
            match event {
                Event::ClientMessage(message) => self.hear(message),
                Event::SelectionNotify(answer) => {
                    let named = [answer.time, answer.selection, answer.target];
                    assert_eq!(named, self.asked);
                    assert_eq!(answer.requestor, self.own_window);
                    let (property, kind) = (answer.property, xproto::AtomEnum::ANY);
                    self.answer = Some((property != x11rb::NONE).then(|| {
                        let cookie =
                            self.xcb
                                .get_property(true, self.own_window, property, kind, 0, 1024);
                        (property, cookie.unwrap().reply().unwrap())
                    }));
                }
                _ => {}
            }
        }
    }

    fn hear(&mut self, message: xproto::ClientMessageEvent) {
        assert_eq!(
            message.window, self.window,
            "messages name the window under the pointer"
        );
        let [source, flags, position, time, action] = message.data.as_data32();
        let is = |name: &[u8]| atom(&self.xcb, name) == message.type_;
        let went_to_an_app_that_quit = self.heard.is_empty() && !is(b"XdndEnter");
        if went_to_an_app_that_quit {
            return;
        }
        let is_over = matches!(self.heard.last(), Some(&"enter" | &"position"));
        assert_eq!(is(b"XdndEnter"), !is_over, "one drag at a time");
        assert!(!is_over || source == self.source, "one drag at a time");
        if is(b"XdndEnter") {
            assert_eq!(position, atom(&self.xcb, b"text/uri-list"));
            let program = !self.xcb.setup().resource_id_mask;
            let owner = drag_owner(&self.xcb);
            assert_eq!(
                owner & program,
                source & program,
                "Ardia owns the selection"
            );
            self.source = source;
            self.version = flags >> 24;
            self.heard.push("enter");
            if self.asks_at_once {
                self.asks_for_the_file(x11rb::CURRENT_TIME);
            }
        } else if is(b"XdndPosition") {
            assert_ne!(time, 0, "a position carries the time of the pointer's move");
            self.moved_at = time;
            assert_eq!(action, atom(&self.xcb, b"XdndActionCopy"));
            let position = ((position >> 16) as i16, position as i16);
            let is_there = position == self.last_position;
            self.asked_there = if is_there { self.asked_there + 1 } else { 1 };
            self.last_position = position;
            self.heard.push("position");
            let answers = match self.manner {
                Manner::Silent => &[][..],
                Manner::Refuses => &[false],
                Manner::AnswersInTurn(answers) => answers,
                Manner::RefusesElsewhere(times) if self.asked_there <= times => {
                    &[position == OVER_RECEIVER]
                }
                _ => &[true],
            };
            for accepts in answers {
                self.tell(source, b"XdndStatus", u32::from(*accepts));
            }
        } else if is(b"XdndLeave") {
            self.heard.push("leave");
        } else if is(b"XdndDrop") {
            self.heard.push("drop");
            assert_ne!(position, 0, "a drop carries the time of the release");
            self.dropped_at = position;
            if self.manner != Manner::Stalls {
                self.asks_for_the_file(position);
            }
        }
    }

    fn asks_for(&mut self, format: &[u8], property: xproto::Atom, time: xproto::Timestamp) {
        let [selection, format] = [&b"XdndSelection"[..], format].map(|name| atom(&self.xcb, name));
        self.asked = [time, selection, format];
        self.answer = None;
        self.xcb
            .convert_selection(self.own_window, selection, format, property, time)
            .unwrap();
        self.xcb.flush().unwrap();
    }

    fn asks_for_the_file(&mut self, time: xproto::Timestamp) {
        let property = atom(&self.xcb, b"RECEIVED_FILES");
        self.asks_for(b"text/uri-list", property, time);
    }

    fn is_answered(&mut self) -> Answer {
        self.host.pump_until(
            || {
                self.listen();
                self.answer.is_some()
            },
            "an answer to a request",
        );
        self.answer.take().unwrap()
    }

    fn reads_the_files(&mut self) -> Option<String> {
        let (_, files) = self.is_answered()?;
        assert_eq!(files.type_, atom(&self.xcb, b"text/uri-list"));
        Some(String::from_utf8(files.value).unwrap())
    }

    fn hears_a_key(&self) -> bool {
        self.xcb.sync().unwrap();
        let mut heard = false;
        while let Some(event) = self.xcb.poll_for_event().unwrap() {
            heard |= matches!(event, Event::KeyPress(_));
        }
        heard
    }

    fn is_handed(&mut self, time: xproto::Timestamp) -> Option<String> {
        self.asks_for_the_file(time);
        self.reads_the_files()
    }

    fn hears(&mut self, expected: &'static str) {
        self.host.pump_until(
            || {
                self.listen();
                self.heard.last() == Some(&expected)
            },
            expected,
        );
    }

    fn gets_the_file(&mut self) {
        self.gets(FILE_URI);
    }

    fn gets(&mut self, files: &str) {
        assert_eq!(self.reads_the_files().as_deref(), Some(files));
        if self.manner != Manner::Stalls {
            self.tell(self.source, b"XdndFinished", 1);
        }
    }

    fn answers_each_slowly(&mut self, mut answered: usize) -> bool {
        while !matches!(self.heard.last(), Some(&"drop" | &"leave")) {
            if answered < self.times_heard("position") {
                answered += 1;
                self.tell(self.source, b"XdndStatus", 1);
            }
            self.host.pump_for(2 * A_SECOND_ANSWER_COUNTS);
            self.listen();
        }
        answered == self.times_heard("position")
    }

    fn times_heard(&self, message: &str) -> usize {
        self.heard.iter().filter(|heard| **heard == message).count()
    }
}

fn child_window(
    xcb: &RustConnection,
    parent: xproto::Window,
    (x, y): (i16, i16),
    side: u16,
) -> xproto::Window {
    let window = xcb.generate_id().unwrap();
    let attributes = xproto::CreateWindowAux::new()
        .override_redirect(1)
        .event_mask(xproto::EventMask::KEY_PRESS);
    let kind = xproto::WindowClass::INPUT_OUTPUT;
    xcb.create_window(0, window, parent, x, y, side, side, 0, kind, 0, &attributes)
        .unwrap();
    xcb.map_window(window).unwrap();
    window
}

fn set_u32(
    xcb: &RustConnection,
    window: xproto::Window,
    name: &[u8],
    kind: xproto::AtomEnum,
    value: u32,
) {
    let mode = xproto::PropMode::REPLACE;
    xcb.change_property32(mode, window, atom(xcb, name), kind, &[value])
        .unwrap();
}

fn drag_owner(xcb: &RustConnection) -> xproto::Window {
    let selection = atom(xcb, b"XdndSelection");
    let cookie = xcb.get_selection_owner(selection).unwrap();
    cookie.reply().unwrap().owner
}

fn exists(xcb: &RustConnection, window: xproto::Window) -> bool {
    let cookie = xcb.get_window_attributes(window).unwrap();
    cookie.reply().is_ok()
}

struct Source<'a> {
    host: &'a PollLoop,
    engine: &'a RustConnection,
    window: Rc<dyn PlatformWindow>,
    xid: xproto::Window,
    told: Rc<RefCell<Vec<&'static str>>>,
    moves: Rc<Cell<usize>>,
    at: Rc<Cell<Point<Pixels>>>,
    armed: Rc<Cell<bool>>,
    file: Rc<Cell<&'static str>>,
    next_file: Rc<Cell<Option<&'static str>>>,
}

impl<'a> Source<'a> {
    fn new(host: &'a PollLoop, platform: &Rc<dyn Platform>, engine: &'a RustConnection) -> Self {
        let (window, xid) = open_at_the_pointer(platform, engine, 40);
        host.pump_until(|| is_viewable(engine, xid), "the source window to map");
        place(engine, xid, SOURCE);
        host.pump_until(
            || device_bounds(window.as_ref()) == SOURCE,
            "the source window to settle",
        );
        let window: Rc<dyn PlatformWindow> = Rc::from(window);
        assert!(window.can_start_external_drag());
        let told = Rc::new(RefCell::new(Vec::new()));
        let moves = Rc::new(Cell::new(0));
        let file = Rc::new(Cell::new(FILE));
        let next_file = Rc::new(Cell::new(None));
        let at = Rc::new(Cell::new(Point::default()));
        let armed = Rc::new(Cell::new(false));
        window.on_input(Box::new({
            let (window, told, moves) = (Rc::downgrade(&window), told.clone(), moves.clone());
            let (file, at, armed) = (file.clone(), at.clone(), armed.clone());
            let next_file = next_file.clone();
            move |input| {
                match input {
                    PlatformInput::MouseDown(event) if event.button == MouseButton::Left => {
                        armed.set(true);
                    }
                    PlatformInput::MouseDown(_) => told.borrow_mut().push("another button"),
                    PlatformInput::Scroll(_) => told.borrow_mut().push("scroll"),
                    PlatformInput::MouseUp(_) => told.borrow_mut().push("mouse up"),
                    PlatformInput::MouseMove(_) if armed.take() => {
                        let files = FileDragPaths::new([(PathBuf::from(file.get()), false)]);
                        let window = window.upgrade().expect("the source window is open");
                        if !window.start_external_drag(&ExternalDragPayload::Files(files)) {
                            told.borrow_mut().push("not started");
                        }
                        file.set(next_file.take().unwrap_or(file.get()));
                    }
                    PlatformInput::MouseMove(_) => moves.set(moves.get() + 1),
                    PlatformInput::KeyDown(event) if event.keystroke.key == "escape" => {
                        told.borrow_mut().push("escape");
                    }
                    PlatformInput::FileDrop(event) => told.borrow_mut().push(match event {
                        FileDropEvent::Entered { position, paths } => {
                            at.set(position);
                            assert_eq!(paths.paths(), [PathBuf::from(FILE)]);
                            "entered"
                        }
                        FileDropEvent::ItemsEntered { .. } => "items",
                        FileDropEvent::Pending { .. } => "pending",
                        FileDropEvent::Submit { .. } => "submit",
                        FileDropEvent::Exited => "exited",
                        FileDropEvent::Ended => "ended",
                    }),
                    _ => {}
                }
                DispatchEventResult::default()
            }
        }));
        Self {
            host,
            engine,
            window,
            xid,
            told,
            moves,
            at,
            armed,
            file,
            next_file,
        }
    }

    fn start(&self) {
        let (host, engine) = (self.host, self.engine);
        self.told.borrow_mut().clear();
        let earlier = drag_owner(engine);
        fake_pointer(engine, xproto::MOTION_NOTIFY_EVENT, 0, Some((150, 120)));
        host.pump_for(Duration::from_millis(20));
        fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        point_at(engine, BESIDE_SOURCE);
        let owners_before = [earlier, x11rb::NONE];
        let starts = || !owners_before.contains(&drag_owner(engine));
        host.pump_until(starts, "the drag to start");
        host.pump_for(Duration::from_millis(20));
        self.moves.set(0);
    }

    fn press_inside(&self, armed: bool) {
        self.told.borrow_mut().clear();
        point_at(self.engine, INSIDE_SOURCE);
        fake_pointer(self.engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        self.host.pump_for(Duration::from_millis(20));
        self.armed.set(armed);
    }

    fn drags_unread(&self, over: Option<(i16, i16)>) {
        fake_pointer(self.engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        point_at(self.engine, BESIDE_SOURCE);
        if let Some(over) = over {
            point_at(self.engine, over);
            let_go(self.engine);
            point_at(self.engine, INSIDE_SOURCE);
        }
    }

    fn starts_by_itself(&self) {
        let files = FileDragPaths::new([(PathBuf::from(FILE), false)]);
        let files = ExternalDragPayload::Files(files);
        assert!(self.window.start_external_drag(&files));
    }

    fn drag_over(&self, receiver: &mut Receiver) {
        self.start();
        point_at(self.engine, OVER_RECEIVER);
        receiver.hears("position");
    }

    fn drag_over_new(&self, manner: Manner) -> Receiver<'a> {
        let mut receiver = Receiver::new(self.host, manner, 5);
        self.drag_over(&mut receiver);
        receiver
    }

    fn drop_on(&self, receiver: &mut Receiver) {
        let_go(self.engine);
        receiver.gets_the_file();
        self.is_done(&["ended"]);
    }

    fn is_told(&self, expected: &[&str]) {
        self.host.pump_until(
            || self.told.borrow().len() >= expected.len(),
            "the source window to hear of its drag",
        );
        self.host.pump_for(Duration::from_millis(20));
        assert_eq!(self.told.borrow().as_slice(), expected);
    }

    fn is_done(&self, told: &[&str]) {
        self.is_told(told);
        nothing_stays_grabbed(self.host, self.engine);
    }

    fn close(self) {
        drop(self.window);
        self.host.pump_for(Duration::from_millis(20));
    }
}

fn open_at_the_pointer(
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
    id: u64,
) -> (Box<dyn PlatformWindow>, xproto::Window) {
    let root = pointers_root(engine);
    let screen = |display: &Rc<dyn gpui::PlatformDisplay>| {
        engine.setup().roots[u64::from(display.id()) as usize].root == root
    };
    let display = platform.displays().into_iter().find(screen);
    let params = WindowParams {
        display_id: display.map(|display| display.id()),
        ..window_params()
    };
    open_window_with(platform, id, params)
}

fn pointers_root(engine: &RustConnection) -> xproto::Window {
    let any = engine.setup().roots[0].root;
    engine.query_pointer(any).unwrap().reply().unwrap().root
}

fn move_to_screen(engine: &RustConnection, screen: usize) {
    let root = engine.setup().roots[screen].root;
    engine
        .warp_pointer(
            x11rb::NONE,
            root,
            0,
            0,
            0,
            0,
            OVER_NOTHING.0,
            OVER_NOTHING.1,
        )
        .unwrap();
    engine.sync().unwrap();
}

fn point_at(engine: &RustConnection, at: (i16, i16)) {
    fake_pointer(engine, xproto::MOTION_NOTIFY_EVENT, 0, Some(at));
}

fn let_go(engine: &RustConnection) {
    fake_pointer(engine, xproto::BUTTON_RELEASE_EVENT, 1, None);
}

const ESCAPE: u32 = 0xff1b;
const CAPS_LOCK: u32 = 0xffe5;
const NUM_LOCK: u32 = 0xff7f;
const NEXT_LAYOUT: u32 = 0xfe08;
const LETTER_A: u32 = 0x61;
const LETTER_W: u32 = 0x77;
const SHIFT: u32 = 0xffe1;
const CONTROL: u32 = 0xffe3;
const ALT: u32 = 0xffe9;

fn key(engine: &RustConnection, keysym: u32) -> xproto::Keycode {
    let first = engine.setup().min_keycode;
    let count = engine.setup().max_keycode - first + 1;
    let keys = engine
        .get_keyboard_mapping(first, count)
        .unwrap()
        .reply()
        .unwrap();
    let width = usize::from(keys.keysyms_per_keycode);
    let index = keys.keysyms.iter().position(|&found| found == keysym);
    first + (index.expect("a keyboard has the key") / width) as u8
}

fn locks_on(engine: &RustConnection) -> xproto::KeyButMask {
    let root = pointers_root(engine);
    let pointer = engine.query_pointer(root).unwrap().reply().unwrap();
    pointer.mask & (xproto::KeyButMask::LOCK | xproto::KeyButMask::MOD2)
}

fn press(engine: &RustConnection, keysym: u32) {
    let key = key(engine, keysym);
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, key, None);
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, key, None);
}

struct Shortcut<'a>(&'a RustConnection);

impl<'a> Shortcut<'a> {
    fn on_escape(program: &'a RustConnection, modifiers: xproto::ModMask) -> Self {
        let (key, mode) = (key(program, ESCAPE), xproto::GrabMode::ASYNC);
        for screen in &program.setup().roots {
            program
                .grab_key(false, screen.root, modifiers, key, mode, mode)
                .unwrap()
                .check()
                .expect("nobody else holds Escape");
        }
        Self(program)
    }
}

impl Drop for Shortcut<'_> {
    fn drop(&mut self) {
        let (key, modifiers) = (xproto::Grab::ANY, xproto::ModMask::ANY);
        for screen in &self.0.setup().roots {
            self.0.ungrab_key(key, screen.root, modifiers).unwrap();
        }
        self.0.sync().unwrap();
    }
}

fn nothing_stays_grabbed(host: &PollLoop, engine: &RustConnection) {
    host.pump_for(Duration::from_millis(20));
    assert!(pointer_is_free(engine), "the pointer is free after a drag");
    drop(Shortcut::on_escape(engine, xproto::ModMask::ANY));
}

pub(super) fn run(host: &PollLoop, platform: &Rc<dyn Platform>, engine: &RustConnection) {
    let source = Source::new(host, platform, engine);
    let private = Manner::Answers(Some(b"XdndActionPrivate"));
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 5), 5);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 3), 3);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 7), 5);
    another_app_receives_the_file(&source, Receiver::new(host, private, 5), 5);
    another_app_receives_the_file(&source, Receiver::behind_a_proxy(host), 5);
    another_app_receives_the_file(&source, Receiver::with_a_stale_proxy(host), 5);
    an_app_hears_of_a_move_before_the_next_check(&source);
    an_app_with_too_old_a_version_hears_nothing(&source);
    a_drag_without_files_stays_in_the_window(&source);
    an_app_learns_the_formats_and_gets_no_other(&source);
    a_release_nobody_has_read_yet_still_drops(&source);
    a_release_that_never_comes_ends_the_drag(&source);
    a_new_press_after_a_lost_release_starts_afresh(&source);
    other_buttons_reach_nobody_during_a_drag(&source);
    a_dialog_and_another_window_that_closes_leave_the_drag_alone(&source, platform);
    a_busy_app_still_gets_the_drop(&source);
    a_closed_window_gets_no_older_drops_file(&source);
    for (manner, takes_it) in [
        (Manner::Refuses, false),
        (Manner::Answers(Some(b"XdndActionMove")), false),
        (Manner::Answers(Some(b"XdndActionAsk")), false),
        (Manner::Answers(None), false),
        (Manner::AnswersInTurn(&[false, false]), false),
        (Manner::AnswersInTurn(&[true, false]), false),
        (Manner::AnswersInTurn(&[false, true]), true),
        (Manner::RefusesElsewhere(2), true),
    ] {
        for rests in [true, false] {
            an_apps_last_word_counts(&source, manner, takes_it, rests);
        }
    }
    a_drop_waits_for_the_answer_to_its_own_place(&source);
    a_new_drag_replaces_one_the_same_app_has_not_taken(&source);
    overlapping_drags_never_mix_up_their_files(&source);
    an_app_that_never_finishes_keeps_no_files_from_others(&source);
    a_drag_that_lost_its_files_to_another_program_never_drops(&source);
    a_lost_selection_nobody_took_changes_nothing(&source);
    a_drop_sent_before_another_programs_drag_stays_a_drop(&source);
    a_loss_heard_after_the_next_drag_began_still_counts(&source);
    a_drag_read_too_late_leaves_another_programs_alone(&source);
    a_drag_read_after_another_programs_was_over_still_lands(&source);
    two_drags_read_at_once_keep_their_own_files(&source);
    a_drag_starts_right_after_another_programs(&source);
    another_programs_link_and_text_land_while_a_drop_waits(&source);
    another_programs_drag_and_ours_in_every_order(&source);
    a_silent_app_soon_lets_the_pointer_go(&source);
    a_window_that_closes_lets_the_pointer_go(&source);
    let mut silent = Receiver::new(host, Manner::Silent, 5);
    a_silent_app_holds_up_nothing(&source, &mut silent);
    an_app_that_quits_under_the_pointer_holds_up_nothing(&source);
    let typed_in = Receiver::new(host, Manner::Accepts, 5);
    escape_cancels_the_drag_and_nobody_else_hears_it(&source, &typed_in);
    let (caps, num) = (xproto::KeyButMask::LOCK, xproto::KeyButMask::MOD2);
    for (locks, on) in [
        (&[CAPS_LOCK][..], caps),
        (&[NUM_LOCK], num),
        (&[CAPS_LOCK, NUM_LOCK], caps | num),
    ] {
        locks.iter().for_each(|lock| press(engine, *lock));
        assert_eq!(locks_on(engine), on);
        escape_cancels_the_drag_and_nobody_else_hears_it(&source, &typed_in);
        locks.iter().for_each(|lock| press(engine, *lock));
        assert_eq!(locks_on(engine), xproto::KeyButMask::default());
    }
    an_escape_held_after_it_cancelled_a_drag_reaches_nobody(&source, &typed_in);
    escape_is_known_by_its_name_not_its_place(&source, &typed_in);
    drop(typed_in);
    escape_let_go_after_an_earlier_drag_cancels_no_other(&source);
    escape_with_a_modifier_is_not_the_drags(&source);
    escape_leaves_it_to_real_focus_whether_the_window_is_active(&source);
    a_key_let_go_while_a_drag_has_the_keyboard_is_known(&source, platform);
    a_drag_works_while_another_program_keeps_escape(&source);
    a_release_over_nothing_ends_the_drag(&source);
    a_drag_begins_where_the_pointer_is(&source);
    a_move_from_before_the_press_is_not_the_drags(&source);
    a_page_inside_the_window_receives_the_file(&source);
    silent.hears("leave");
    silent.tell(silent.source, b"XdndStatus", 1);
    host.pump_for(Duration::from_millis(50));
    silent.listen();
    assert_eq!(silent.times_heard("position"), 1);
    assert_eq!(silent.times_heard("drop"), 0);
    source.close();
    closing_the_window_mid_drag_ends_the_drag(host, platform, engine);
    if engine.setup().roots.len() > 1 {
        a_drag_from_a_second_screen_works_there_and_on_the_first(host, platform, engine);
        move_to_screen(engine, 0);
    } else {
        eprintln!("attached_linux: a drag on a second screen skipped, there is only one");
    }
    an_app_keeps_its_file_in_every_order(engine);
    let scaled_app = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(SCALED_APP)
        .env("GPUI_X11_SCALE_FACTOR", "2")
        .status();
    assert!(scaled_app.unwrap().success());
}

fn another_app_receives_the_file(source: &Source, mut receiver: Receiver, version: u32) {
    source.start();
    for step in 0..20 {
        point_at(source.engine, (OVER_RECEIVER.0 + step, OVER_RECEIVER.1));
    }
    receiver.hears("position");
    assert_eq!(receiver.heard[..2], ["enter", "position"]);
    assert_eq!(receiver.version, version);
    let_go(source.engine);
    receiver.gets_the_file();
    assert_eq!(
        receiver.last_position,
        (OVER_RECEIVER.0 + 19, OVER_RECEIVER.1)
    );
    assert_eq!(receiver.times_heard("enter"), 1);
    assert_eq!(receiver.times_heard("drop"), 1);
    assert_eq!(receiver.times_heard("leave"), 0);
    source.is_done(&["ended"]);
    let window = receiver.xcb.get_window_attributes(receiver.window).unwrap();
    assert_eq!(
        window.reply().unwrap().all_event_masks,
        xproto::EventMask::KEY_PRESS,
        "nobody else listens to an app's window after its drop"
    );
    assert_eq!(
        source.moves.get(),
        0,
        "the drag keeps the pointer's moves to itself"
    );
}

fn an_app_hears_of_a_move_before_the_next_check(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Accepts);
    let waits = (1..=8).map(|step| {
        let (at, moved_at) = ((OVER_RECEIVER.0 + step, OVER_RECEIVER.1), Instant::now());
        point_at(source.engine, at);
        source.host.pump_until(
            || {
                receiver.listen();
                receiver.last_position == at
            },
            "the receiver to hear of a move",
        );
        moved_at.elapsed()
    });
    let shortest = waits.min().unwrap();
    assert!(shortest < CHECK_INTERVAL / 2, "it waited {shortest:?}");
    source.drop_on(&mut receiver);
}

fn an_app_with_too_old_a_version_hears_nothing(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 2);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    source.is_done(&["ended"]);
    receiver.listen();
    assert!(receiver.heard.is_empty());
}

fn a_drag_without_files_stays_in_the_window(source: &Source) {
    let owner = drag_owner(source.engine);
    let relative = FileDragPaths::new([(PathBuf::from("no/file/url"), false)]);
    for payload in [
        ExternalDragPayload::Files(relative),
        ExternalDragPayload::Text("text".into()),
    ] {
        assert!(!source.window.start_external_drag(&payload));
    }
    assert_eq!(drag_owner(source.engine), owner);
    nothing_stays_grabbed(source.host, source.engine);
}

fn an_apps_last_word_counts(source: &Source, manner: Manner, takes_it: bool, rests: bool) {
    let mut receiver = Receiver::new(source.host, manner, 5);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    if rests {
        receiver.hears("position");
        source.host.pump_for(Duration::from_millis(50));
    }
    let at = (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1);
    point_at(source.engine, at);
    let let_go_at = Instant::now();
    let_go(source.engine);
    point_at(source.engine, INSIDE_SOURCE);
    if takes_it {
        receiver.gets_the_file();
    } else {
        receiver.hears("leave");
        assert!(
            let_go_at.elapsed() >= ASKING_AGAIN,
            "a page has time to look"
        );
    }
    source.host.pump_for(Duration::from_millis(50));
    receiver.listen();
    let (drops, leaves) = (usize::from(takes_it), usize::from(!takes_it));
    for (message, times) in [("enter", 1), ("drop", drops), ("leave", leaves)] {
        assert_eq!(receiver.times_heard(message), times, "{message}");
    }
    assert_eq!(receiver.last_position, at, "where the button was let go");
    let asked = receiver.times_heard("position");
    assert!(asked <= 2 + 25, "it was asked {asked} times");
    source.is_done(&["ended"]);
}

fn a_drop_waits_for_the_answer_to_its_own_place(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let at = (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1);
    for comes_back in [false, true] {
        let mut slow = source.drag_over_new(Manner::Silent);
        if comes_back {
            point_at(engine, OVER_NOTHING);
            host.pump_for(A_SECOND_ANSWER_COUNTS);
        }
        point_at(engine, (OVER_RECEIVER.0 + 1, OVER_RECEIVER.1));
        host.pump_for(A_SECOND_ANSWER_COUNTS);
        if !comes_back {
            for accepts in [0, 1] {
                slow.tell(slow.source, b"XdndStatus", accepts);
            }
            host.pump_for(A_SECOND_ANSWER_COUNTS / 4);
        }
        point_at(engine, at);
        let_go(engine);
        assert!(
            slow.answers_each_slowly(usize::from(!comes_back)),
            "a drop before the answer to its place, comes back: {comes_back}"
        );
        slow.gets_the_file();
        assert_eq!(slow.last_position, at);
        source.is_done(&["ended"]);
    }
}

fn a_new_drag_replaces_one_the_same_app_has_not_taken(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Silent);
    let_go(source.engine);
    source.host.pump_for(Duration::from_millis(50));
    receiver.listen();
    assert_eq!(receiver.times_heard("leave"), 0, "it still waits");
    let first = receiver.source;
    source.file.set(NEWER_FILE);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    source.host.pump_until(
        || {
            receiver.listen();
            receiver.source != first && receiver.heard.last() == Some(&"position")
        },
        "the app to hear of the new drag",
    );
    receiver.manner = Manner::Stalls;
    for drag in [first, receiver.source] {
        receiver.tell(drag, b"XdndStatus", 1);
    }
    let_go(source.engine);
    receiver.hears("drop");
    let time = receiver.dropped_at;
    assert_eq!(receiver.is_handed(time).as_deref(), Some(NEWER_FILE_URI));
    receiver.tell(receiver.source, b"XdndFinished", 1);
    source.host.pump_for(ASKING_AGAIN);
    receiver.listen();
    assert_eq!(receiver.times_heard("drop"), 1);
    assert_eq!(receiver.times_heard("leave"), 1);
    source.file.set(FILE);
    source.is_done(&["ended"]);
}

fn an_app_learns_the_formats_and_gets_no_other(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Accepts);
    let [targets, uri_list, property] = [&b"TARGETS"[..], b"text/uri-list", b"RECEIVED_FILES"]
        .map(|name| atom(&receiver.xcb, name));
    let now = x11rb::CURRENT_TIME;
    receiver.asks_for(b"TARGETS", property, now);
    let (_, formats) = receiver.is_answered().unwrap();
    assert_eq!(formats.type_, u32::from(xproto::AtomEnum::ATOM));
    let formats: Vec<_> = formats.value32().unwrap().collect();
    assert_eq!(formats, [targets, uri_list]);
    receiver.asks_for(b"UTF8_STRING", property, now);
    assert!(receiver.is_answered().is_none());
    receiver.asks_for(b"text/uri-list", x11rb::NONE, now);
    let (chosen, files) = receiver.is_answered().unwrap();
    assert_eq!(chosen, uri_list, "without a property the format names it");
    assert_eq!(files.value, FILE_URI.as_bytes());
    source.drop_on(&mut receiver);
}

fn a_release_nobody_has_read_yet_still_drops(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Accepts);
    let (busy_server, _) = x11rb::connect(None).expect("another X client");
    busy_server.grab_server().unwrap();
    busy_server.sync().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(CHECK_INTERVAL);
        let_go(&busy_server);
    });
    receiver.gets_the_file();
    release.join().unwrap();
    source.is_done(&["ended"]);
}

fn a_release_that_never_comes_ends_the_drag(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let mut receiver = source.drag_over_new(Manner::Accepts);
    engine.unmap_window(source.xid).unwrap();
    engine.sync().unwrap();
    let_go(engine);
    receiver.hears("leave");
    source.is_told(&["ended"]);
    assert_eq!(receiver.times_heard("drop"), 0);
    engine.map_window(source.xid).unwrap();
    host.pump_until(|| is_viewable(engine, source.xid), "the window to be back");
    nothing_stays_grabbed(host, engine);
}

fn a_new_press_after_a_lost_release_starts_afresh(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    source.start();
    engine.unmap_window(source.xid).unwrap();
    engine.sync().unwrap();
    let_go(engine);
    engine.map_window(source.xid).unwrap();
    engine.sync().unwrap();
    source.file.set(NEWER_FILE);
    point_at(engine, INSIDE_SOURCE);
    fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
    point_at(engine, BESIDE_SOURCE);
    host.pump_for(Duration::from_millis(20));
    point_at(engine, OVER_RECEIVER);
    receiver.hears("position");
    let_go(engine);
    receiver.gets(NEWER_FILE_URI);
    source.file.set(FILE);
    source.is_done(&["ended", "ended"]);
}

fn other_buttons_reach_nobody_during_a_drag(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Accepts);
    for button in [3, 4, 5, 8] {
        fake_pointer(source.engine, xproto::BUTTON_PRESS_EVENT, button, None);
        fake_pointer(source.engine, xproto::BUTTON_RELEASE_EVENT, button, None);
    }
    source.drop_on(&mut receiver);
}

fn a_dialog_and_another_window_that_closes_leave_the_drag_alone(
    source: &Source,
    platform: &Rc<dyn Platform>,
) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    focus_window(source.host, source.engine, source.xid);
    source.drag_over(&mut receiver);
    let below = |kind| WindowParams {
        kind,
        bounds: Bounds::new(point(px(600.), px(600.)), size(px(200.), px(100.))),
        ..window_params()
    };
    let (dialog, xid) = open_window_with(platform, 49, below(WindowKind::Dialog));
    assert_eq!(transient_for(source.engine, xid), Some(source.xid));
    drop(open_window_with(platform, 50, below(WindowKind::Normal)));
    source.host.pump_for(Duration::from_millis(20));
    source.drop_on(&mut receiver);
    drop(dialog);
    source.host.pump_for(Duration::from_millis(20));
}

fn a_busy_app_still_gets_the_drop(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Silent);
    let_go(source.engine);
    source.is_told(&["ended"]);
    source.host.pump_for(A_BUSY_APPS_ANSWER);
    receiver.manner = Manner::Accepts;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.gets_the_file();
}

fn overlapping_drags_never_mix_up_their_files(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let (file, newer_file) = (Some(FILE_URI.into()), Some(NEWER_FILE_URI.into()));
    let mut receiver = Receiver::new(host, Manner::Stalls, 5);
    source.start();
    point_at(engine, OVER_RECEIVER);
    let_go(engine);
    receiver.hears("drop");
    let (first, first_drop) = (receiver.source, receiver.dropped_at);
    host.pump_for(2 * CHECK_INTERVAL);
    source.file.set(NEWER_FILE);
    source.drag_over(&mut receiver);
    assert_eq!(receiver.is_handed(first_drop), file);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), None);
    host.pump_for(Duration::from_millis(20));
    receiver.manner = Manner::Silent;
    let_go(engine);
    host.pump_for(Duration::from_millis(20));
    receiver.tell(first, b"XdndStatus", 0);
    host.pump_for(Duration::from_millis(20));
    receiver.manner = Manner::Stalls;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.hears("drop");
    let (second, second_drop) = (receiver.source, receiver.dropped_at);
    assert_eq!(receiver.is_handed(second_drop), newer_file);
    assert_eq!(receiver.is_handed(first_drop), file);
    Receiver::new(host, Manner::Accepts, 5).tell(first, b"XdndFinished", 1);
    assert_eq!(receiver.is_handed(first_drop), file);
    receiver.tell(first, b"XdndFinished", 1);
    assert_eq!(receiver.is_handed(first_drop), None);
    assert_eq!(receiver.is_handed(x11rb::CURRENT_TIME), newer_file);
    let window = std::mem::replace(&mut receiver.window, x11rb::NONE);
    receiver.tell(second, b"XdndFinished", 1);
    receiver.window = window;
    assert_eq!(receiver.is_handed(second_drop), None);
    source.file.set(FILE);
    source.is_done(&["ended"]);
}

fn an_app_that_never_finishes_keeps_no_files_from_others(source: &Source) {
    let (host, now) = (source.host, x11rb::CURRENT_TIME);
    let (file, newer_file) = (Some(FILE_URI.into()), Some(NEWER_FILE_URI.into()));
    let mut stuck = source.drag_over_new(Manner::Stalls);
    let_go(source.engine);
    stuck.hears("drop");
    source.file.set(NEWER_FILE);
    let mut other = source.drag_over_new(Manner::Stalls);
    assert_eq!(other.is_handed(now), newer_file);
    assert_eq!(stuck.is_handed(now), file);
    let_go(source.engine);
    other.hears("drop");
    assert_eq!(other.is_handed(now), newer_file);
    let window = stuck.window;
    stuck.xcb.destroy_window(window).unwrap();
    stuck.xcb.sync().unwrap();
    other.tell(other.source, b"XdndFinished", 1);
    drop(other);
    let root = pointers_root(&stuck.xcb);
    stuck.window = child_window(&stuck.xcb, root, RECEIVER, 200);
    stuck.own_window = stuck.window;
    let aware = xproto::AtomEnum::ATOM;
    set_u32(&stuck.xcb, stuck.window, b"XdndAware", aware, 5);
    stuck.xcb.sync().unwrap();
    assert_eq!(stuck.is_handed(now), file, "it only closed the window");
    source.drag_over(&mut stuck);
    assert_eq!(stuck.is_handed(now), newer_file);
    let_go(source.engine);
    stuck.hears("drop");
    stuck.tell(stuck.source, b"XdndFinished", 1);
    source.file.set(FILE);
    let window = an_app_quits_while_it_takes_a_drop(source);
    let mut restarted = Receiver::new(host, Manner::Stalls, 5);
    assert_eq!(
        restarted.window, window,
        "X gives a new app the IDs of one that quit"
    );
    source.drag_over(&mut restarted);
    let_go(source.engine);
    restarted.hears("drop");
    assert_eq!(restarted.is_handed(now), file);
    source.is_done(&["ended"]);
}

fn a_closed_window_gets_no_older_drops_file(source: &Source) {
    let now = x11rb::CURRENT_TIME;
    let mut app = Receiver::new(source.host, Manner::Stalls, 5);
    let root = pointers_root(&app.xcb);
    app.own_window = child_window(&app.xcb, root, (-50, -50), 10);
    source.drag_over(&mut app);
    let_go(source.engine);
    app.hears("drop");
    let (older_window, older) = (app.window, app.source);
    app.window = child_window(&app.xcb, root, RECEIVER, 200);
    let aware = xproto::AtomEnum::ATOM;
    set_u32(&app.xcb, app.window, b"XdndAware", aware, 5);
    app.xcb.sync().unwrap();
    source.file.set(NEWER_FILE);
    source.drag_over(&mut app);
    let_go(source.engine);
    app.hears("drop");
    assert_eq!(app.is_handed(now), None, "it could mean either");
    app.asks_for_the_file(now);
    app.xcb.destroy_window(app.window).unwrap();
    app.xcb.sync().unwrap();
    assert_eq!(app.reads_the_files(), None, "not the older drop's file");
    app.tell(app.source, b"XdndFinished", 1);
    assert_eq!(app.is_handed(now).as_deref(), Some(FILE_URI));
    app.window = older_window;
    app.tell(older, b"XdndFinished", 1);
    source.file.set(FILE);
    source.is_done(&["ended"]);
}

fn another_program_drags(engine: &RustConnection) -> RustConnection {
    another_program_drags_since(engine, x11rb::CURRENT_TIME)
}

fn another_program_drags_since(engine: &RustConnection, time: xproto::Timestamp) -> RustConnection {
    let (program, _) = x11rb::connect(None).expect("another X client");
    let window = child_window(&program, pointers_root(&program), (-50, -50), 10);
    let selection = atom(&program, b"XdndSelection");
    program
        .set_selection_owner(window, selection, time)
        .unwrap();
    program.sync().unwrap();
    assert_eq!(drag_owner(engine), window);
    program
}

fn server_time(program: &RustConnection) -> xproto::Timestamp {
    let window = child_window(program, pointers_root(program), (-50, -50), 10);
    let property = atom(program, b"TIME_OF_THIS_CHANGE");
    let changes =
        xproto::ChangeWindowAttributesAux::new().event_mask(xproto::EventMask::PROPERTY_CHANGE);
    program.change_window_attributes(window, &changes).unwrap();
    set_u32(
        program,
        window,
        b"TIME_OF_THIS_CHANGE",
        xproto::AtomEnum::CARDINAL,
        0,
    );
    program.flush().unwrap();
    loop {
        if let Event::PropertyNotify(change) = program.wait_for_event().unwrap()
            && change.atom == property
        {
            return change.time;
        }
    }
}

fn a_drag_that_lost_its_files_to_another_program_never_drops(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let mut slow = source.drag_over_new(Manner::Silent);
    let_go(engine);
    source.is_told(&["ended"]);
    let program = another_program_drags(engine);
    let taken_at = Instant::now();
    slow.hears("leave");
    assert!(taken_at.elapsed() < A_BUSY_APPS_ANSWER, "it hears at once");
    slow.manner = Manner::Accepts;
    slow.tell(slow.source, b"XdndStatus", 1);
    for _ in 0..2 {
        host.pump_for(CHECK_INTERVAL);
        slow.listen();
    }
    assert_eq!(slow.times_heard("drop"), 0);
    drop((slow, program));

    for manner in [Manner::Accepts, Manner::Silent, Manner::Refuses] {
        let mut receiver = source.drag_over_new(manner);
        let _program = another_program_drags(engine);
        host.pump_for(CHECK_INTERVAL);
        let asked = receiver.times_heard("position");
        let let_go_at = Instant::now();
        let_go(engine);
        receiver.hears("leave");
        assert!(let_go_at.elapsed() < A_BUSY_APPS_ANSWER, "it hears at once");
        assert!(receiver.times_heard("position") <= asked + 1, "asked again");
        assert_eq!(receiver.times_heard("drop"), 0);
        source.is_done(&["ended"]);
    }

    source.start();
    let _program = another_program_drags(engine);
    point_at(engine, INSIDE_SOURCE);
    source.is_told(&["entered"]);
    let_go(engine);
    source.is_done(&["entered", "pending", "submit", "ended"]);
}

fn a_lost_selection_nobody_took_changes_nothing(source: &Source) {
    let mut receiver = source.drag_over_new(Manner::Silent);
    let_go(source.engine);
    source.is_told(&["ended"]);
    let lost = xproto::SelectionClearEvent {
        response_type: xproto::SELECTION_CLEAR_EVENT,
        sequence: 0,
        time: x11rb::CURRENT_TIME,
        owner: receiver.source,
        selection: atom(&receiver.xcb, b"XdndSelection"),
    };
    let nobody = xproto::EventMask::NO_EVENT;
    let sent = receiver.xcb.send_event(false, lost.owner, nobody, lost);
    sent.unwrap().check().unwrap();
    source.host.pump_for(CHECK_INTERVAL);
    receiver.manner = Manner::Accepts;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.gets_the_file();
    assert_eq!(receiver.times_heard("leave"), 0);
}

fn a_drop_sent_before_another_programs_drag_stays_a_drop(source: &Source) {
    let engine = source.engine;
    let mut receiver = source.drag_over_new(Manner::Stalls);
    let_go(engine);
    receiver.hears("drop");
    let (first, dropped_at) = (receiver.source, receiver.dropped_at);
    let program = another_program_drags(engine);
    let its_time = server_time(&program);
    source.host.pump_for(CHECK_INTERVAL);
    receiver.listen();
    assert_eq!(receiver.heard.last(), Some(&"drop"), "nothing follows it");
    source.start();
    let_go(engine);
    let late = receiver.is_handed(its_time);
    assert_eq!(late, None, "it asks for the other program's drag");
    let file = receiver.is_handed(dropped_at);
    assert_eq!(file.as_deref(), Some(FILE_URI), "the files are back");
    receiver.tell(first, b"XdndFinished", 1);
    source.is_done(&["ended"]);
    drop(program);
}

fn a_loss_heard_after_the_next_drag_began_still_counts(source: &Source) {
    let engine = source.engine;
    let (file, newer_file) = (Some(FILE_URI.into()), Some(NEWER_FILE_URI.into()));
    let mut receiver = source.drag_over_new(Manner::Stalls);
    let_go(engine);
    receiver.hears("drop");
    let (first, first_drop) = (receiver.source, receiver.dropped_at);
    focus_window(source.host, engine, receiver.window);
    source.press_inside(false);
    source.starts_by_itself();
    press(engine, ESCAPE);
    let_go(engine);
    source.is_done(&["ended"]);
    source.file.set(NEWER_FILE);
    let its_time = server_time(engine);
    a_moment_passes(engine);
    source.press_inside(true);
    point_at(engine, BESIDE_SOURCE);
    let program = another_program_drags_since(engine, its_time);
    point_at(engine, OVER_RECEIVER);
    receiver.hears("position");
    let late = receiver.is_handed(its_time);
    assert_eq!(late, None, "it asks for the other program's drag");
    let_go(engine);
    receiver.hears("drop");
    assert_eq!(receiver.is_handed(receiver.dropped_at), newer_file);
    assert_eq!(receiver.is_handed(first_drop), file);
    receiver.tell(first, b"XdndFinished", 1);
    receiver.tell(receiver.source, b"XdndFinished", 1);
    source.file.set(FILE);
    source.is_done(&["ended"]);
    drop(program);
}

fn a_moment_passes(xcb: &RustConnection) {
    let now = server_time(xcb);
    while server_time(xcb) == now {}
}

fn is_done_with_its_drag(program: &RustConnection) {
    let selection = atom(program, b"XdndSelection");
    program
        .set_selection_owner(x11rb::NONE, selection, x11rb::CURRENT_TIME)
        .unwrap();
    program.sync().unwrap();
}

fn windows(xcb: &RustConnection) -> usize {
    let tree = xcb.query_tree(pointers_root(xcb)).unwrap();
    tree.reply().unwrap().children.len()
}

fn a_drag_read_too_late_leaves_another_programs_alone(source: &Source) {
    let engine = source.engine;
    let mut kept = source.drag_over_new(Manner::Stalls);
    let_go(engine);
    kept.hears("drop");
    source.is_done(&["ended"]);
    for button_is_up in [false, true] {
        source.press_inside(false);
        let_go(engine);
        source.is_told(&["mouse up"]);
        source.told.borrow_mut().clear();
        source.drags_unread(None);
        if button_is_up {
            let_go(engine);
        }
        a_moment_passes(engine);
        let program = another_program_drags(engine);
        let (its_window, windows_before) = (drag_owner(engine), windows(engine));
        source.host.pump_for(CHECK_INTERVAL);
        assert_eq!(drag_owner(engine), its_window, "its drag goes on");
        assert_eq!(windows(engine), windows_before, "nothing of ours is left");
        if !button_is_up {
            source.is_told(&["not started"]);
            drop(Shortcut::on_escape(engine, xproto::ModMask::ANY));
            let_go(engine);
        }
        source.is_done(&["not started", "mouse up"]);
        drop(program);
    }
    source.start();
    let_go(engine);
    source.is_done(&["ended"]);
    let file = kept.is_handed(kept.dropped_at);
    assert_eq!(file.as_deref(), Some(FILE_URI), "the older drop is kept");
    kept.tell(kept.source, b"XdndFinished", 1);
}

fn a_drag_read_after_another_programs_was_over_still_lands(source: &Source) {
    let engine = source.engine;
    for is_let_go in [false, true] {
        let mut receiver = Receiver::new(source.host, Manner::Stalls, 5);
        source.press_inside(false);
        let_go(engine);
        source.is_told(&["mouse up"]);
        source.told.borrow_mut().clear();
        source.drags_unread(is_let_go.then_some(OVER_RECEIVER));
        if !is_let_go {
            point_at(engine, OVER_RECEIVER);
        }
        a_moment_passes(engine);
        let program = another_program_drags(engine);
        let its_time = server_time(&program);
        a_moment_passes(&program);
        is_done_with_its_drag(&program);
        receiver.hears(if is_let_go { "drop" } else { "position" });
        let late = receiver.is_handed(its_time);
        assert_eq!(late, None, "it asks for the other program's drag");
        let hovers = receiver.is_handed(receiver.moved_at);
        assert_eq!(hovers.as_deref(), Some(FILE_URI));
        if !is_let_go {
            let_go(engine);
            receiver.hears("drop");
        }
        let lands = receiver.is_handed(receiver.dropped_at);
        assert_eq!(lands.as_deref(), Some(FILE_URI));
        receiver.tell(receiver.source, b"XdndFinished", 1);
        source.is_done(&["ended"]);
    }
}

fn two_drags_read_at_once_keep_their_own_files(source: &Source) {
    let engine = source.engine;
    for another_drags in [false, true] {
        let mut first = Receiver::new(source.host, Manner::Stalls, 5);
        let mut second = Receiver::second(source.host, Manner::Stalls);
        source.press_inside(false);
        let_go(engine);
        source.is_told(&["mouse up"]);
        source.told.borrow_mut().clear();
        source.next_file.set(Some(NEWER_FILE));
        source.drags_unread(Some(OVER_RECEIVER));
        source.drags_unread(Some(OVER_SECOND_RECEIVER));
        if another_drags {
            a_moment_passes(engine);
            is_done_with_its_drag(&another_program_drags(engine));
        }
        first.hears("drop");
        second.hears("drop");
        let files = [&mut first, &mut second].map(|app| app.is_handed(app.dropped_at));
        let own_files = [FILE_URI, NEWER_FILE_URI].map(|file| Some(file.to_owned()));
        assert_eq!(files, own_files);
        for app in [first, second] {
            app.tell(app.source, b"XdndFinished", 1);
        }
        source.file.set(FILE);
        source.is_done(&["ended", "ended"]);
    }
}

fn a_drag_starts_right_after_another_programs(source: &Source) {
    for ends in [None, Some(is_done_with_its_drag as fn(&RustConnection))] {
        let program = another_program_drags(source.engine);
        if let Some(ends) = ends {
            ends(&program);
        }
        let mut receiver = source.drag_over_new(Manner::Accepts);
        source.drop_on(&mut receiver);
    }
    drop(another_program_drags(source.engine));
    let mut receiver = source.drag_over_new(Manner::Accepts);
    source.drop_on(&mut receiver);
}

fn tells(over: xproto::Window, program: &RustConnection, name: &[u8], data: [u32; 5]) {
    let message = xproto::ClientMessageEvent::new(32, over, atom(program, name), data);
    let nobody = xproto::EventMask::NO_EVENT;
    program.send_event(false, over, nobody, message).unwrap();
    program.sync().unwrap();
}

const BEFORE_ANY_DRAG: xproto::Timestamp = 7;

fn moves_over(
    over: xproto::Window,
    program: &RustConnection,
    from: xproto::Window,
    time: xproto::Timestamp,
) {
    let at = (INSIDE_SOURCE.0 as u32) << 16 | INSIDE_SOURCE.1 as u32;
    let copy = atom(program, b"XdndActionCopy");
    tells(over, program, b"XdndPosition", [from, 0, at, time, copy]);
}

fn enters(
    over: xproto::Window,
    program: &RustConnection,
    from: xproto::Window,
    kind: xproto::Atom,
    time: xproto::Timestamp,
) {
    tells(over, program, b"XdndEnter", [from, 5 << 24, kind, 0, 0]);
    moves_over(over, program, from, time);
}

fn hands_over(program: &RustConnection, asked: &xproto::SelectionRequestEvent, data: &str) {
    let (mode, bytes) = (xproto::PropMode::REPLACE, data.as_bytes());
    program
        .change_property8(mode, asked.requestor, asked.property, asked.target, bytes)
        .unwrap();
    let answer = xproto::SelectionNotifyEvent {
        response_type: xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: asked.time,
        requestor: asked.requestor,
        selection: asked.selection,
        target: asked.target,
        property: asked.property,
    };
    let nobody = xproto::EventMask::NO_EVENT;
    program
        .send_event(false, asked.requestor, nobody, answer)
        .unwrap();
    program.flush().unwrap();
}

fn hears_finished(program: &RustConnection, event: &Event) -> Option<u32> {
    match event {
        Event::ClientMessage(message) if message.type_ == atom(program, b"XdndFinished") => {
            Some(message.data.as_data32()[1])
        }
        _ => None,
    }
}

fn another_programs_link_and_text_land_while_a_drop_waits(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    for (kind, data) in [
        (&b"text/uri-list"[..], "https://drag.test/"),
        (b"UTF8_STRING", "a piece of text"),
    ] {
        let mut slow = source.drag_over_new(Manner::Silent);
        let_go(engine);
        source.is_told(&["ended"]);
        let program = another_program_drags(engine);
        let kind = atom(&program, kind);
        let mut finished = Vec::new();
        let mut serve = || {
            while let Some(event) = program.poll_for_event().unwrap() {
                if let Event::SelectionRequest(asked) = &event {
                    assert_eq!((asked.requestor, asked.target), (source.xid, kind));
                    hands_over(&program, asked, data);
                }
                finished.extend(hears_finished(&program, &event));
            }
            finished.len()
        };
        let from = drag_owner(engine);
        enters(source.xid, &program, from, kind, BEFORE_ANY_DRAG);
        let has_come = || {
            serve();
            source.told.borrow().contains(&"items")
        };
        host.pump_until(has_come, "the other program's drag to come in");
        tells(source.xid, &program, b"XdndDrop", [from, 0, 8, 0, 0]);
        host.pump_until(|| serve() == 1, "the other program's drop to be taken");
        assert_eq!(finished, [1]);
        source.is_done(&["ended", "pending", "items", "submit"]);
        slow.hears("leave");
        assert_eq!(slow.times_heard("drop"), 0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    Enters,
    Moves,
    HandsOver,
    Drops,
    Leaves,
    TakesTheSelection,
    OursBegins,
    OursEnds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    OverAnApp,
    OverASilentApp,
    OverArdia,
    Escape,
    EscapeWithTheButtonHeld,
}

fn orders(ours_is_asked: bool) -> Vec<Vec<Turn>> {
    use Turn::*;
    let mut orders = Vec::new();
    for theirs in [
        &[Enters, HandsOver, Drops][..],
        &[Enters, Drops, HandsOver],
        &[Enters, HandsOver, Moves, Drops],
        &[Enters, Moves, HandsOver, Drops],
        &[Enters, Moves, Drops, HandsOver],
        &[Enters, HandsOver, Leaves],
        &[Enters, Leaves, HandsOver],
        &[Enters, HandsOver, Moves, Leaves],
        &[Enters, Moves, HandsOver, Leaves],
        &[Enters, Moves, Leaves, HandsOver],
        &[Enters, TakesTheSelection, Moves, HandsOver, Drops],
        &[Enters, TakesTheSelection, Enters, HandsOver, Drops],
    ] {
        let (latest_start, shortest) = if ours_is_asked {
            (0, 0)
        } else {
            (theirs.len() - 1, 1)
        };
        for begins in 0..=latest_start {
            for ends in begins + shortest..=theirs.len() {
                let mut order = theirs.to_vec();
                order.insert(ends, OursEnds);
                order.insert(begins, OursBegins);
                orders.push(order);
            }
        }
    }
    orders
}

#[derive(Default)]
struct Due {
    ours_is_held: bool,
    selection_is_ours: bool,
    is_here: bool,
    asked_ourselves: bool,
    has_come: bool,
    is_known: bool,
    is_shown: bool,
    is_dropped: bool,
}

#[derive(Debug, PartialEq)]
struct Heard {
    window: Vec<&'static str>,
    finished: Vec<u32>,
    may_drop: Option<bool>,
}

impl Due {
    fn after(&mut self, turn: Turn, end: End) -> Heard {
        let (mut window, mut finished, mut may_drop) = (Vec::new(), Vec::new(), None);
        match turn {
            Turn::Enters => {
                *self = Self {
                    ours_is_held: self.ours_is_held,
                    selection_is_ours: self.selection_is_ours,
                    is_here: true,
                    asked_ourselves: self.selection_is_ours,
                    ..Self::default()
                };
            }
            Turn::HandsOver => self.has_come = self.is_here && !self.asked_ourselves,
            Turn::Drops => self.is_dropped = true,
            Turn::TakesTheSelection => self.selection_is_ours = false,
            Turn::OursBegins => {
                (self.ours_is_held, self.is_known, self.is_shown) = (true, false, false);
                self.selection_is_ours = true;
                window.extend((end == End::OverArdia).then_some("entered"));
            }
            Turn::OursEnds => {
                self.ours_is_held = end == End::EscapeWithTheButtonHeld;
                window.extend(
                    (end == End::OverArdia)
                        .then_some(["pending", "submit"])
                        .into_iter()
                        .flatten(),
                );
                window.push("ended");
            }
            Turn::Moves | Turn::Leaves => {}
        }
        let is_theirs = !matches!(
            turn,
            Turn::OursBegins | Turn::OursEnds | Turn::TakesTheSelection
        );
        let is_settled = self.is_here && (self.has_come || self.asked_ourselves);
        if is_theirs && is_settled && turn != Turn::Leaves {
            let lands = self.has_come && !self.ours_is_held;
            if lands && !self.is_shown {
                (self.is_known, self.is_shown) = (true, true);
                window.push("items");
            }
            if self.is_dropped {
                self.is_here = false;
                finished.push(u32::from(lands));
                window.extend(lands.then_some("submit"));
            }
        }
        if matches!(turn, Turn::Enters | Turn::Moves) {
            may_drop = Some(!self.ours_is_held && !self.asked_ourselves);
            if !self.ours_is_held {
                self.is_known = true;
                window.push("pending");
            }
        }
        if turn == Turn::Leaves {
            self.is_here = false;
            window.extend(
                self.is_known
                    .then_some(["pending", "exited"])
                    .into_iter()
                    .flatten(),
            );
        }
        Heard {
            window,
            finished,
            may_drop,
        }
    }
}

struct AnotherProgram<'a> {
    host: &'a PollLoop,
    xcb: RustConnection,
    window: xproto::Window,
    over: xproto::Window,
    time: xproto::Timestamp,
    asked: Option<xproto::SelectionRequestEvent>,
    finished: Vec<u32>,
    may_drop: Option<bool>,
    answers: usize,
}

impl<'a> AnotherProgram<'a> {
    fn drags(
        host: &'a PollLoop,
        engine: &RustConnection,
        over: xproto::Window,
        time: xproto::Timestamp,
    ) -> Self {
        let xcb = another_program_drags(engine);
        Self {
            host,
            window: drag_owner(engine),
            xcb,
            over,
            time,
            asked: None,
            finished: Vec::new(),
            may_drop: None,
            answers: 0,
        }
    }

    fn listen(&mut self) {
        self.xcb.sync().unwrap();
        while let Some(event) = self.xcb.poll_for_event().unwrap() {
            self.finished.extend(hears_finished(&self.xcb, &event));
            match event {
                Event::SelectionRequest(asked) if asked.property != self.asks_itself() => {
                    self.asked = Some(asked);
                }
                Event::SelectionNotify(_) => self.answers += 1,
                Event::ClientMessage(message)
                    if message.type_ == atom(&self.xcb, b"XdndStatus") =>
                {
                    self.may_drop = Some(message.data.as_data32()[1] & 1 == 1);
                }
                _ => {}
            }
        }
    }

    fn asks_itself(&self) -> xproto::Atom {
        atom(&self.xcb, b"ARDIA_ASKS_ITSELF")
    }

    fn lets_ardia_ask_itself(&self) {
        let [selection, files] =
            [&b"XdndSelection"[..], b"text/uri-list"].map(|name| atom(&self.xcb, name));
        let formats = atom(&self.xcb, b"TARGETS");
        for (format, time) in [
            (formats, x11rb::CURRENT_TIME),
            (formats, self.time),
            (files, x11rb::CURRENT_TIME),
        ] {
            let property = self.asks_itself();
            self.xcb
                .convert_selection(self.over, selection, format, property, time)
                .unwrap();
        }
    }

    fn ardia_got_nothing(&self) -> bool {
        let (property, any) = (self.asks_itself(), xproto::AtomEnum::ANY);
        let cookie = self.xcb.get_property(true, self.over, property, any, 0, 1);
        cookie.unwrap().reply().unwrap().type_ == x11rb::NONE
    }

    fn waits_until_ardia_has_read_everything(&mut self) {
        let ask = xproto::SelectionRequestEvent {
            response_type: xproto::SELECTION_REQUEST_EVENT,
            sequence: 0,
            time: x11rb::CURRENT_TIME,
            owner: self.over,
            requestor: self.window,
            selection: atom(&self.xcb, b"XdndSelection"),
            target: atom(&self.xcb, b"NOTHING_ARDIA_KNOWS"),
            property: x11rb::NONE,
        };
        let host = self.host;
        for _ in 0..3 {
            let (nobody, before) = (xproto::EventMask::NO_EVENT, self.answers);
            self.xcb.send_event(false, self.over, nobody, ask).unwrap();
            self.xcb.sync().unwrap();
            let is_answered = || {
                self.listen();
                self.answers > before
            };
            host.pump_until(is_answered, "an answer to a request");
        }
    }

    fn waits_until_ours_begins(&mut self, engine: &RustConnection) {
        let earlier = drag_owner(engine);
        point_at(engine, INSIDE_SOURCE);
        self.waits_until_ardia_has_read_everything();
        fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        point_at(engine, BESIDE_SOURCE);
        self.waits_until_ardia_has_read_everything();
        assert_ne!(drag_owner(engine), earlier, "our drag has begun");
    }

    fn does(&self, turn: Turn) {
        let (xcb, from, over) = (&self.xcb, self.window, self.over);
        let (time, dropped_at) = (self.time, self.time + 1);
        match turn {
            Turn::Enters => enters(over, xcb, from, atom(xcb, b"text/uri-list"), time),
            Turn::Moves => moves_over(over, xcb, from, time),
            Turn::HandsOver => {
                if let Some(asked) = &self.asked {
                    hands_over(xcb, asked, "https://drag.test/");
                }
            }
            Turn::Drops => tells(over, xcb, b"XdndDrop", [from, 0, dropped_at, 0, 0]),
            Turn::TakesTheSelection => {
                let selection = atom(xcb, b"XdndSelection");
                xcb.set_selection_owner(from, selection, x11rb::CURRENT_TIME)
                    .unwrap();
                xcb.sync().unwrap();
            }
            _ => tells(over, xcb, b"XdndLeave", [from, 0, 0, 0, 0]),
        }
    }
}

struct Orders<'a> {
    host: &'a PollLoop,
    engine: &'a RustConnection,
    heard: &'a RefCell<Vec<&'static str>>,
    in_an_app: bool,
    played: usize,
    wrong: Vec<String>,
}

impl<'a> Orders<'a> {
    fn keeps_an_older_drop(&self, over: xproto::Window) -> Receiver<'a> {
        let (host, engine) = (self.host, self.engine);
        let mut kept = Receiver::new(host, Manner::Stalls, 5);
        AnotherProgram::drags(host, engine, over, BEFORE_ANY_DRAG).waits_until_ours_begins(engine);
        point_at(engine, OVER_RECEIVER);
        let_go(engine);
        kept.hears("drop");
        kept
    }

    fn play(
        &mut self,
        over: xproto::Window,
        end: End,
        time: xproto::Timestamp,
        gets_ready: impl Fn(),
    ) {
        let (host, engine) = (self.host, self.engine);
        let manner = match end {
            End::OverASilentApp => Manner::Silent,
            _ => Manner::Accepts,
        };
        let mut receiver = Receiver::new(host, manner, 5);
        let to_the_pointer = xproto::InputFocus::POINTER_ROOT;
        engine
            .set_input_focus(to_the_pointer, to_the_pointer, x11rb::CURRENT_TIME)
            .unwrap();
        for order in orders(time != BEFORE_ANY_DRAG) {
            if self.in_an_app && time != BEFORE_ANY_DRAG && order.contains(&Turn::Leaves) {
                continue;
            }
            let mut due = Due::default();
            let expected = order.iter().map(|turn| {
                let cant_begin = *turn == Turn::OursBegins && due.is_shown && due.is_here;
                let mut heard = due.after(*turn, end);
                if self.in_an_app {
                    let is_ours = *turn == Turn::OursEnds;
                    heard.window.retain(|word| *word == "submit");
                    heard
                        .window
                        .iter_mut()
                        .for_each(|word| *word = if is_ours { "our file" } else { "their link" });
                }
                (!(cant_begin && self.in_an_app)).then_some(heard)
            });
            let Some(expected) = expected.collect::<Option<Vec<Heard>>>() else {
                continue;
            };
            gets_ready();
            let mut program = AnotherProgram::drags(host, engine, over, time);
            let mut ours_lost_its_files = false;
            let mut differs = None;
            self.heard.borrow_mut().clear();
            for (at, (turn, expected)) in order.iter().zip(expected).enumerate() {
                let ours = |turn| order[..at].contains(&turn);
                match (*turn, end) {
                    (Turn::TakesTheSelection, _) => {
                        if !ours(Turn::OursEnds) {
                            ours_lost_its_files = ours(Turn::OursBegins);
                        } else if end == End::OverAnApp {
                            receiver.hears("drop");
                        }
                        program.does(*turn);
                    }
                    (Turn::OursBegins, End::OverArdia) => {
                        program.waits_until_ours_begins(engine);
                        point_at(engine, INSIDE_SOURCE);
                    }
                    (Turn::OursBegins, _) => {
                        program.waits_until_ours_begins(engine);
                        point_at(engine, OVER_RECEIVER);
                        receiver.hears("position");
                    }
                    (Turn::OursEnds, End::OverAnApp | End::OverASilentApp | End::OverArdia) => {
                        let_go(engine);
                    }
                    (Turn::OursEnds, _) => {
                        press(engine, ESCAPE);
                        receiver.hears("leave");
                        if end == End::Escape {
                            let_go(engine);
                        }
                    }
                    _ => program.does(*turn),
                }
                program.lets_ardia_ask_itself();
                program.waits_until_ardia_has_read_everything();
                assert!(program.ardia_got_nothing(), "{turn:?} in {order:?}");
                let may_drop = program.may_drop.take();
                let heard = Heard {
                    window: std::mem::take(&mut *self.heard.borrow_mut()),
                    finished: std::mem::take(&mut program.finished),
                    may_drop: may_drop.filter(|_| expected.may_drop.is_some()),
                };
                if heard != expected {
                    differs.get_or_insert(format!("{turn:?}: {heard:?} instead of {expected:?}"));
                }
            }
            match end {
                End::OverAnApp if ours_lost_its_files => receiver.hears("leave"),
                End::OverAnApp => receiver.gets_the_file(),
                End::OverASilentApp => {
                    another_program_drags(engine);
                    receiver.hears("leave");
                }
                End::EscapeWithTheButtonHeld => let_go(engine),
                End::OverArdia | End::Escape => {}
            }
            self.played += 1;
            self.wrong
                .extend(differs.map(|what| format!("{end:?} at {time}: {order:?}\n    {what}")));
        }
    }

    fn are_right(self) {
        let (wrong, played) = (self.wrong.len(), self.played);
        let which = self.wrong.join("\n");
        assert!(wrong == 0, "{wrong} of {played} orders are wrong:\n{which}");
        nothing_stays_grabbed(self.host, self.engine);
    }
}

const A_LONG_TIME: xproto::Timestamp = 1_000_000;

const ENDS: [End; 4] = [
    End::OverAnApp,
    End::OverArdia,
    End::Escape,
    End::EscapeWithTheButtonHeld,
];

fn after_a_kept_drop(kept: &Receiver) -> impl Iterator<Item = (End, xproto::Timestamp)> {
    let (before_ours, after_ours) = (kept.dropped_at + 1, kept.dropped_at + A_LONG_TIME);
    let over_an_app = [End::OverAnApp, End::OverASilentApp];
    ENDS.map(|end| (end, before_ours))
        .into_iter()
        .chain(over_an_app.map(|end| (end, after_ours)))
}

fn another_programs_drag_and_ours_in_every_order(source: &Source) {
    let mut orders = Orders {
        host: source.host,
        engine: source.engine,
        heard: &source.told,
        in_an_app: false,
        played: 0,
        wrong: Vec::new(),
    };
    for end in ENDS {
        orders.play(source.xid, end, BEFORE_ANY_DRAG, || {});
    }
    let kept = orders.keeps_an_older_drop(source.xid);
    for (end, time) in after_a_kept_drop(&kept) {
        orders.play(source.xid, end, time, || {});
    }
    orders.are_right();
}

struct DownloadsAndDrops {
    landed: Rc<RefCell<Vec<&'static str>>>,
    drawn: Rc<Cell<usize>>,
}

impl Render for DownloadsAndDrops {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        let lands = |what| {
            let landed = self.landed.clone();
            move || landed.borrow_mut().push(what)
        };
        let (file, copy, link) = (
            lands("our file"),
            lands("a copy of our file"),
            lands("their link"),
        );
        div()
            .id("downloads and drops")
            .size_full()
            .on_drag(PathBuf::from(FILE), |_, _, _, cx| cx.new(|_| Blank))
            .external_drag_payload(|path: &PathBuf, _, _| {
                let files = FileDragPaths::new([(path.clone(), false)]);
                Some(ExternalDragPayload::Files(files))
            })
            .on_drop(move |_: &PathBuf, _, _| file())
            .on_drop(move |_: &ExternalPaths, _, _| copy())
            .on_drop(move |_: &ExternalItems, _, _| link())
    }
}

fn an_app_lets_go_of_a_drag_that_did_not_start(
    host: &PollLoop,
    engine: &RustConnection,
    draws: impl Fn(),
    has_a_drag: impl Fn() -> bool,
) {
    for button_is_up in [false, true] {
        draws();
        point_at(engine, INSIDE_SOURCE);
        host.pump_for(Duration::from_millis(20));
        fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
        point_at(engine, BESIDE_SOURCE);
        if button_is_up {
            let_go(engine);
        }
        a_moment_passes(engine);
        let _program = another_program_drags(engine);
        let its_window = drag_owner(engine);
        host.pump_for(CHECK_INTERVAL);
        assert_eq!(drag_owner(engine), its_window, "its drag goes on");
        assert_eq!(has_a_drag(), !button_is_up, "it lasts until the release");
        if !button_is_up {
            let_go(engine);
        }
        host.pump_until(|| !has_a_drag(), "the app to let go of its drag");
        nothing_stays_grabbed(host, engine);
    }
    draws();
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    point_at(engine, INSIDE_SOURCE);
    host.pump_for(Duration::from_millis(20));
    fake_pointer(engine, xproto::BUTTON_PRESS_EVENT, 1, None);
    point_at(engine, BESIDE_SOURCE);
    host.pump_for(Duration::from_millis(20));
    point_at(engine, OVER_RECEIVER);
    receiver.hears("position");
    let_go(engine);
    receiver.gets_the_file();
}

fn an_app_keeps_its_file_in_every_order(engine: &RustConnection) {
    let host = Rc::new(PollLoop::default());
    let application =
        gpui_platform::attached_linux_application(host.clone()).expect("an attached X11 app");
    let handle = application.run_embedded(|_| {});
    let landed = Rc::new(RefCell::new(Vec::new()));
    let open = || {
        let drawn = Rc::new(Cell::new(0));
        let view = DownloadsAndDrops {
            landed: landed.clone(),
            drawn: drawn.clone(),
        };
        let window: AnyWindowHandle = handle
            .update(|cx| cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| view)))
            .expect("an attached app opens windows")
            .into();
        let xid = handle.update(|cx| {
            let raw = |_, window: &mut Window, _: &mut gpui::App| match window
                .window_handle()
                .expect("a window handle")
                .as_raw()
            {
                RawWindowHandle::Xcb(handle) => handle.window.get(),
                RawWindowHandle::Xlib(handle) => handle.window as u32,
                _ => panic!("an X11 window has an X window ID"),
            };
            window.update(cx, raw).expect("the window is open")
        });
        host.pump_until(|| is_viewable(engine, xid), "the app's window to map");
        (window, xid, drawn)
    };
    let (_, other, _) = open();
    place(engine, other, SOURCE);
    let (window, xid, drawn) = open();
    place(engine, xid, SOURCE);
    let draws = || {
        let before = drawn.get();
        handle.update(|cx| {
            let refresh = |_, window: &mut Window, _: &mut gpui::App| window.refresh();
            window.update(cx, refresh).expect("the window is open");
        });
        host.pump_until(|| drawn.get() > before, "the app's window to draw");
    };
    host.pump_for(Duration::from_millis(100));
    let has_a_drag = || handle.update(|cx| cx.has_active_drag());
    an_app_lets_go_of_a_drag_that_did_not_start(&host, engine, draws, has_a_drag);
    let mut orders = Orders {
        host: &host,
        engine,
        heard: &landed,
        in_an_app: true,
        played: 0,
        wrong: Vec::new(),
    };
    for (over, end) in ENDS
        .map(|end| (xid, end))
        .into_iter()
        .chain([(other, End::OverArdia)])
    {
        orders.play(over, end, BEFORE_ANY_DRAG, draws);
    }
    draws();
    let kept = orders.keeps_an_older_drop(xid);
    for (end, time) in after_a_kept_drop(&kept) {
        orders.play(xid, end, time, draws);
    }
    orders.are_right();
    handle.update(|cx| cx.quit());
    host.pump_until(
        || host.quit_requested.get(),
        "the app's quit to reach the host",
    );
}

pub const STUCK_APP: &str = "a stuck app";

pub fn be_a_stuck_app() {
    let host = PollLoop::default();
    let mut receiver = Receiver::new(&host, Manner::Stalls, 5);
    receiver.asks_at_once = true;
    println!("{}", receiver.window);
    receiver.hears("drop");
    receiver.gets_the_file();
}

fn an_app_quits_while_it_takes_a_drop(source: &Source) -> xproto::Window {
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(STUCK_APP)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = std::io::BufReader::new(app.stdout.take().unwrap());
    let mut window = String::new();
    std::io::BufRead::read_line(&mut output, &mut window).unwrap();
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    let has_quit = || app.try_wait().unwrap().is_some_and(|quit| quit.success());
    source
        .host
        .pump_until(has_quit, "the other app to get its drop and quit");
    source.host.pump_for(Duration::from_millis(20));
    window.trim().parse().unwrap()
}

fn a_silent_app_soon_lets_the_pointer_go(source: &Source) {
    let mut silent = source.drag_over_new(Manner::Silent);
    let left_at = Instant::now();
    point_at(source.engine, INSIDE_SOURCE);
    source.is_told(&["entered"]);
    assert!(left_at.elapsed() < A_BUSY_APPS_ANSWER);
    silent.hears("leave");
    let_go(source.engine);
    source.is_done(&["entered", "pending", "submit", "ended"]);
    assert_eq!(silent.times_heard("drop"), 0);
}

fn a_window_that_closes_lets_the_pointer_go(source: &Source) {
    let mut beneath = Receiver::new(source.host, Manner::Accepts, 5);
    let closes = source.drag_over_new(Manner::Silent);
    let at = (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1);
    point_at(source.engine, at);
    source.host.pump_for(Duration::from_millis(20));
    drop(closes);
    beneath.hears("position");
    assert_eq!(beneath.last_position, at);
    source.drop_on(&mut beneath);
}

fn a_silent_app_holds_up_nothing(source: &Source, receiver: &mut Receiver) {
    source.drag_over(receiver);
    point_at(source.engine, (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1));
    let_go(source.engine);
    source.is_done(&["ended"]);
    receiver.listen();
    assert_eq!(receiver.heard, ["enter", "position"]);
}

fn an_app_that_quits_under_the_pointer_holds_up_nothing(source: &Source) {
    drop(source.drag_over_new(Manner::Silent));
    let _keeps_the_window_ids_apart = x11rb::connect(None).expect("an X client");
    let mut next = Receiver::new(source.host, Manner::Accepts, 5);
    point_at(source.engine, (OVER_RECEIVER.0 + 5, OVER_RECEIVER.1));
    source.drop_on(&mut next);
}

fn escape_cancels_the_drag_and_nobody_else_hears_it(source: &Source, typed_in: &Receiver) {
    let engine = source.engine;
    let (window_manager, _) = x11rb::connect(None).expect("a window manager's X client");
    let alt_escape = Shortcut::on_escape(&window_manager, xproto::ModMask::M1);
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    focus_window(source.host, engine, typed_in.window);
    typed_in.hears_a_key();
    source.drag_over(&mut receiver);
    press(engine, ESCAPE);
    receiver.hears("leave");
    source.is_told(&["ended"]);
    assert!(!typed_in.hears_a_key(), "the drag's Escape is its own");
    point_at(engine, INSIDE_SOURCE);
    point_at(engine, OVER_RECEIVER);
    source.host.pump_for(Duration::from_millis(50));
    assert_eq!(
        source.moves.get(),
        0,
        "moves with the button still held start no other drag"
    );
    let_go(engine);
    source.is_told(&["ended"]);
    receiver.listen();
    assert_eq!(receiver.times_heard("drop"), 0);
    drop(alt_escape);
    nothing_stays_grabbed(source.host, engine);
    press(engine, ESCAPE);
    assert!(typed_in.hears_a_key(), "Escape is back with everybody");
}

fn an_escape_held_after_it_cancelled_a_drag_reaches_nobody(source: &Source, typed_in: &Receiver) {
    let (engine, host) = (source.engine, source.host);
    let escape = key(engine, ESCAPE);
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    typed_in.hears_a_key();
    source.drag_over(&mut receiver);
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, escape, None);
    receiver.hears("leave");
    host.pump_for(A_KEY_REPEATS);
    let_go(engine);
    host.pump_for(CHECK_INTERVAL);
    assert!(!typed_in.hears_a_key(), "a held Escape stays the drag's");
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, escape, None);
    source.is_done(&["ended"]);
    press(engine, ESCAPE);
    assert!(typed_in.hears_a_key(), "Escape is back with everybody");
}

fn escape_is_known_by_its_name_not_its_place(source: &Source, typed_in: &Receiver) {
    let (engine, host) = (source.engine, source.host);
    let last_key = engine.setup().max_keycode;
    let next_layout = last_key - 1;
    assert!(key(engine, ESCAPE) < next_layout);
    let named = |key, names: &[u32]| {
        engine
            .change_keyboard_mapping(1, key, names.len() as u8, names)
            .unwrap();
        engine.sync().unwrap();
        host.pump_for(Duration::from_millis(50));
    };
    let tap = |key| {
        fake_pointer(engine, xproto::KEY_PRESS_EVENT, key, None);
        fake_pointer(engine, xproto::KEY_RELEASE_EVENT, key, None);
        host.pump_for(Duration::from_millis(20));
    };
    named(next_layout, &[NEXT_LAYOUT]);
    let in_the_first = [ESCAPE, x11rb::NO_SYMBOL, LETTER_A, x11rb::NO_SYMBOL];
    let in_the_second = [LETTER_A, x11rb::NO_SYMBOL, ESCAPE, x11rb::NO_SYMBOL];
    for (names, layout) in [(in_the_first, 0), (in_the_second, 1)] {
        named(last_key, &names);
        (0..layout).for_each(|_| tap(next_layout));
        typed_in.hears_a_key();
        let mut receiver = Receiver::new(host, Manner::Accepts, 5);
        source.drag_over(&mut receiver);
        tap(last_key);
        receiver.hears("leave");
        let_go(engine);
        source.is_done(&["ended"]);
        assert!(!typed_in.hears_a_key());
        (0..layout).for_each(|_| tap(next_layout));
    }
    for key in [next_layout, last_key] {
        named(key, &[x11rb::NO_SYMBOL]);
    }
}

fn escape_with_a_modifier_is_not_the_drags(source: &Source) {
    let engine = source.engine;
    focus_window(source.host, engine, source.xid);
    for modifier in [SHIFT, CONTROL, ALT].map(|modifier| key(engine, modifier)) {
        let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
        source.drag_over(&mut receiver);
        fake_pointer(engine, xproto::KEY_PRESS_EVENT, modifier, None);
        press(engine, ESCAPE);
        fake_pointer(engine, xproto::KEY_RELEASE_EVENT, modifier, None);
        source.is_told(&["escape"]);
        let_go(engine);
        receiver.gets_the_file();
        source.is_done(&["escape", "ended"]);
    }
}

fn escape_let_go_after_an_earlier_drag_cancels_no_other(source: &Source) {
    let engine = source.engine;
    let escape = key(engine, ESCAPE);
    let repeats = |mode| {
        let once = xproto::ChangeKeyboardControlAux::new()
            .key(u32::from(escape))
            .auto_repeat_mode(mode);
        engine.change_keyboard_control(&once).unwrap();
    };
    repeats(xproto::AutoRepeatMode::OFF);
    source.start();
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, escape, None);
    source.is_told(&["ended"]);
    let_go(engine);
    let mut receiver = source.drag_over_new(Manner::Accepts);
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, escape, None);
    source.host.pump_for(Duration::from_millis(20));
    source.drop_on(&mut receiver);
    repeats(xproto::AutoRepeatMode::ON);
}

fn escape_leaves_it_to_real_focus_whether_the_window_is_active(source: &Source) {
    let (host, engine) = (source.host, source.engine);
    let other = Receiver::new(host, Manner::Accepts, 5);
    let (told, mut was_active) = (source.told.clone(), true);
    let window = &source.window;
    window.on_active_status_change(Box::new(move |active| {
        if std::mem::replace(&mut was_active, active) != active {
            told.borrow_mut().push("focus changed");
        }
    }));
    for focused in [source.xid, other.window] {
        focus_window(host, engine, focused);
        source.start();
        point_at(engine, INSIDE_SOURCE);
        source.is_told(&["entered"]);
        press(engine, ESCAPE);
        source.is_told(&["entered", "exited", "ended"]);
        let_go(engine);
        source.is_done(&["entered", "exited", "ended"]);
    }
    let (window_manager, _) = x11rb::connect(None).expect("a window manager's X client");
    let grab = |window| {
        let mode = xproto::GrabMode::ASYNC;
        let grabbed = window_manager
            .grab_keyboard(false, window, x11rb::CURRENT_TIME, mode, mode)
            .unwrap();
        assert_eq!(grabbed.reply().unwrap().status, xproto::GrabStatus::SUCCESS);
        host.pump_for(Duration::from_millis(20));
    };
    let ungrab = || {
        window_manager.ungrab_keyboard(x11rb::CURRENT_TIME).unwrap();
        window_manager.sync().unwrap();
        host.pump_for(Duration::from_millis(20));
    };
    focus_window(host, engine, source.xid);
    source.told.borrow_mut().clear();
    grab(other.window);
    source.is_told(&["focus changed"]);
    ungrab();
    source.is_told(&["focus changed", "focus changed"]);
    source.start();
    grab(pointers_root(engine));
    focus_window(host, engine, other.window);
    ungrab();
    source.is_told(&["focus changed"]);
    let_go(engine);
    source.is_done(&["focus changed", "ended"]);
    window.on_active_status_change(Box::new(|_| {}));
}

fn a_key_let_go_while_a_drag_has_the_keyboard_is_known(
    source: &Source,
    platform: &Rc<dyn Platform>,
) {
    let (host, engine) = (source.host, source.engine);
    let [w, a, escape] = [LETTER_W, LETTER_A, ESCAPE].map(|keysym| key(engine, keysym));
    let goes = |key, down| {
        let kind = [xproto::KEY_RELEASE_EVENT, xproto::KEY_PRESS_EVENT][usize::from(down)];
        fake_pointer(engine, kind, key, None);
        host.pump_for(Duration::from_millis(50));
    };
    let held = || {
        let names = ["w", "a", "escape"].into_iter();
        let is_held = |name: &&str| gpui::key_hold(&[name.to_string()]).survived_a_closing();
        names.filter(is_held).collect::<Vec<_>>()
    };
    let mut receiver = Receiver::new(host, Manner::Accepts, 5);
    let (closes, closing) = open_at_the_pointer(platform, engine, 41);
    host.pump_until(|| is_viewable(engine, closing), "a second window to map");
    place(engine, closing, BELOW_SOURCE);
    focus_window(host, engine, source.xid);
    goes(w, true);
    goes(a, true);
    source.drag_over(&mut receiver);
    goes(escape, true);
    receiver.hears("leave");
    drop(closes);
    assert_eq!(held(), ["w", "a", "escape"]);
    for key in [w, a] {
        fake_pointer(engine, xproto::KEY_RELEASE_EVENT, key, None);
    }
    host.pump_for(A_KEY_REPEATS);
    host.pump_until(
        || held() == ["escape"],
        "only the drag's Escape to stay held",
    );
    let window = &source.window;
    window.on_active_status_change(Box::new(|_| gpui::note_key_repeats(false)));
    gpui::note_key_repeats(true);
    goes(escape, false);
    host.pump_until(|| held().is_empty(), "the drag's Escape to be let go");
    host.pump_until(|| !gpui::key_repeats(), "the window to hear of its keys");
    window.on_active_status_change(Box::new(|_| {}));
    let_go(engine);
    source.is_done(&["ended"]);
}

fn a_drag_works_while_another_program_keeps_escape(source: &Source) {
    let (program, _) = x11rb::connect(None).expect("another X client");
    let every_escape = Shortcut::on_escape(&program, xproto::ModMask::ANY);
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.start();
    point_at(source.engine, OVER_RECEIVER);
    let_go(source.engine);
    receiver.gets_the_file();
    source.is_told(&["ended"]);
    drop(every_escape);
    nothing_stays_grabbed(source.host, source.engine);
}

fn a_release_over_nothing_ends_the_drag(source: &Source) {
    source.start();
    point_at(source.engine, OVER_NOTHING);
    let_go(source.engine);
    source.is_done(&["ended"]);
    let moves = source.moves.get();
    point_at(source.engine, INSIDE_SOURCE);
    source.host.pump_until(
        || source.moves.get() > moves,
        "the window to follow the pointer again",
    );
}

fn a_drag_begins_where_the_pointer_is(source: &Source) {
    let engine = source.engine;
    for starts_late in [false, true] {
        let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
        source.press_inside(!starts_late);
        point_at(engine, OVER_RECEIVER);
        if starts_late {
            source.host.pump_for(Duration::from_millis(20));
            source.starts_by_itself();
        }
        receiver.hears("position");
        assert_eq!(receiver.last_position, OVER_RECEIVER);
        let_go(engine);
        receiver.gets_the_file();
        source.is_done(&["ended"]);
    }
}

fn a_move_from_before_the_press_is_not_the_drags(source: &Source) {
    let mut receiver = Receiver::new(source.host, Manner::Accepts, 5);
    source.press_inside(false);
    source.starts_by_itself();
    source.host.pump_for(Duration::from_millis(50));
    source.is_told(&[]);
    point_at(source.engine, OVER_RECEIVER);
    receiver.hears("position");
    source.drop_on(&mut receiver);
}

fn a_page_inside_the_window_receives_the_file(source: &Source) {
    let (xcb, _) = x11rb::connect(None).expect("the page's X client");
    let page = child_window(&xcb, source.xid, (200, 100), 150);
    set_u32(&xcb, page, b"XdndAware", xproto::AtomEnum::ATOM, 5);
    xcb.sync().unwrap();
    let mut receiver = Receiver::on(source.host, xcb, page, Manner::Accepts);
    source
        .host
        .pump_until(|| is_viewable(source.engine, page), "the page to show");
    source.start();
    point_at(source.engine, (350, 250));
    source.drop_on(&mut receiver);
}

fn closing_the_window_mid_drag_ends_the_drag(
    host: &PollLoop,
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
) {
    let source = Source::new(host, platform, engine);
    let mut receiver = source.drag_over_new(Manner::Silent);
    let letter = key(engine, LETTER_A);
    let is_held = || gpui::key_hold(&["a".to_owned()]).survived_a_closing();
    fake_pointer(engine, xproto::KEY_PRESS_EVENT, letter, None);
    host.pump_for(Duration::from_millis(20));
    source.close();
    receiver.hears("leave");
    drop(Shortcut::on_escape(engine, xproto::ModMask::ANY));
    assert!(is_held(), "a key that stays down is known");
    fake_pointer(engine, xproto::KEY_RELEASE_EVENT, letter, None);
    host.pump_until(|| !is_held(), "a key let go to be known, too");
    let_go(engine);
    nothing_stays_grabbed(host, engine);
}

fn a_drag_from_a_second_screen_works_there_and_on_the_first(
    host: &PollLoop,
    platform: &Rc<dyn Platform>,
    engine: &RustConnection,
) {
    let mut on_the_first = Receiver::new(host, Manner::Accepts, 5);
    move_to_screen(engine, 1);
    let source = Source::new(host, platform, engine);
    another_app_receives_the_file(&source, Receiver::new(host, Manner::Accepts, 5), 5);
    let there = Receiver::new(host, Manner::Accepts, 5);
    for typed_in in [&there, &on_the_first] {
        escape_cancels_the_drag_and_nobody_else_hears_it(&source, typed_in);
    }
    source.start();
    move_to_screen(engine, 0);
    point_at(engine, OVER_RECEIVER);
    source.drop_on(&mut on_the_first);
    move_to_screen(engine, 1);
    a_key_let_go_while_a_drag_has_the_keyboard_is_known(&source, platform);
    source.close();
    closing_the_window_mid_drag_ends_the_drag(host, platform, engine);
}

pub const SCALED_APP: &str = "a scaled app";

pub fn be_a_scaled_app() {
    let host = Rc::new(PollLoop::default());
    let platform: Rc<dyn Platform> = gpui_linux::attached_linux_platform(host.clone()).unwrap();
    platform.run(Box::new(|| {}));
    let (engine, _) = x11rb::connect(None).expect("an engine's X client");
    let source = Source::new(&host, &platform, &engine);
    source.start();
    point_at(&engine, OVER_NOTHING);
    point_at(&engine, INSIDE_SOURCE);
    source.is_told(&["entered"]);
    assert_eq!(source.at.get(), point(px(100.), px(50.)));
    let_go(&engine);
    source.is_done(&["entered", "pending", "submit", "ended"]);
    assert_eq!(source.moves.get(), 0, "the drag speaks for the pointer");
    let executor = platform.background_executor();
    a_drags_window_is_gone_after_ten_minutes(&source, &executor);
    no_drag_outlives_a_newer_one(&source, &executor);
    source.start();
    source.close();
    let_go(&engine);
    drop((platform, host));
    std::thread::sleep(2 * CHECK_INTERVAL);
}

fn a_drags_window_is_gone_after_ten_minutes(source: &Source, executor: &gpui::BackgroundExecutor) {
    let mut receiver = source.drag_over_new(Manner::Stalls);
    let_go(source.engine);
    receiver.hears("drop");
    source.is_done(&["ended"]);
    let (window, dropped_at) = (receiver.source, receiver.dropped_at);
    SECONDS_AHEAD.fetch_add(11 * 60, Ordering::Relaxed);
    drop(executor.timer(CHECK_INTERVAL));
    source.host.pump_for(2 * CHECK_INTERVAL);
    assert!(
        !exists(source.engine, window),
        "it is gone from the X server"
    );
    assert_eq!(receiver.is_handed(dropped_at), None);
    source.drag_over(&mut receiver);
    let file = receiver.is_handed(x11rb::CURRENT_TIME);
    assert_eq!(file.as_deref(), Some(FILE_URI), "the old drag is forgotten");
    let_go(source.engine);
    source.is_done(&["ended"]);
}

fn no_drag_outlives_a_newer_one(source: &Source, executor: &gpui::BackgroundExecutor) {
    let engine = source.engine;
    let seconds_pass = |seconds| {
        SECONDS_AHEAD.fetch_add(seconds, Ordering::Relaxed);
        drop(executor.timer(CHECK_INTERVAL));
        source.host.pump_for(2 * CHECK_INTERVAL);
    };
    let mut receiver = source.drag_over_new(Manner::Silent);
    let_go(engine);
    source.is_told(&["ended"]);
    source.start();
    let_go(engine);
    source.is_told(&["ended"]);
    seconds_pass(6);
    receiver.manner = Manner::Stalls;
    receiver.tell(receiver.source, b"XdndStatus", 1);
    receiver.hears("drop");
    seconds_pass(596);
    let program = another_program_drags(engine);
    let its_time = server_time(&program);
    source.drag_over(&mut receiver);
    let late = receiver.is_handed(its_time);
    assert_eq!(late, None, "it asks for the other program's drag");
    let_go(engine);
    source.is_done(&["ended"]);
    drop(program);
}

static SECONDS_AHEAD: AtomicI64 = AtomicI64::new(0);

#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(
    clock: libc::clockid_t,
    now: *mut libc::timespec,
) -> libc::c_int {
    let result = unsafe { libc::syscall(libc::SYS_clock_gettime, clock, now) };
    if result == 0 && clock == libc::CLOCK_MONOTONIC {
        unsafe { (*now).tv_sec += SECONDS_AHEAD.load(Ordering::Relaxed) };
    }
    result as libc::c_int
}
