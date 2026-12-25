use std::sync::{Arc, Weak};

use ashpd::desktop::global_shortcuts::{
    Activated, BindShortcutsOptions, Deactivated, GlobalShortcuts, ListShortcutsOptions,
    NewShortcut, Shortcut,
};
use ashpd::desktop::{CreateSessionOptions, Session};
use ashpd::{WindowIdentifier, zbus};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{BoxFuture, Either, Shared};
use futures::{Stream, StreamExt};

use super::answers::{Answer, Answers, Start, Step, step};
use super::{hop, pressed, revoked};
use crate::coordinator::AppCoordinator;
use crate::global_hotkey::registry::{GlobalShortcut, Presses};
use crate::global_hotkey::search::HotKeyRole;
use crate::global_hotkey::{self, Chord};

const ASK_AT_START: bool = true;
const PORTAL_TRIES: u32 = 5;

pub type Parent = Option<Arc<dyn std::any::Any + Send + Sync>>;
pub type QuestionWindow = Shared<BoxFuture<'static, Parent>>;

enum Op {
    Register {
        ticket: u64,
        chord: Chord,
        start: Start,
    },
    Unregister,
    Window(QuestionWindow),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySignal {
    pub session: String,
    pub id: String,
    pub down: bool,
    pub token: Option<String>,
}

struct Live {
    ticket: u64,
    path: String,
    id: String,
    session: Session<GlobalShortcuts>,
}

type Bound = Option<Live>;

fn session_path(session: &Session<GlobalShortcuts>) -> Option<String> {
    serde_json::to_value(session)
        .ok()?
        .as_str()
        .map(str::to_owned)
}

pub fn ticket_for(live: Option<(u64, &str, &str)>, signal: &KeySignal) -> Option<u64> {
    let (ticket, path, id) = live?;
    (path == signal.session && id == signal.id).then_some(ticket)
}

struct Wanted {
    ticket: u64,
    chord: Chord,
    start: Start,
}

pub struct Portal {
    ops: [UnboundedSender<Op>; 2],
    next: u64,
    pub picked: Vec<HotKeyRole>,
}

impl Portal {
    pub fn start(coordinator: Weak<AppCoordinator>, answers: Answers) -> Option<Self> {
        let answers = Arc::new(answers);
        let turns = Arc::new(futures::lock::Mutex::new(()));
        let (ops, serving): (Vec<_>, Vec<_>) = HotKeyRole::ALL
            .into_iter()
            .map(|role| {
                let (ops, waiting) = unbounded();
                let serving = serve(
                    coordinator.clone(),
                    role,
                    answers.clone(),
                    turns.clone(),
                    waiting,
                );
                (ops, serving)
            })
            .unzip();
        let started = crate::counted::thread_under(
            "ardia-global-shortcuts",
            crate::counted::token(),
            move || {
                async_io::block_on(futures::future::join_all(serving));
            },
        );
        if let Err(problem) = started {
            log::warn!("the global shortcut portal thread didn't start: {problem}");
            return None;
        }
        Some(Portal {
            ops: ops.try_into().ok()?,
            next: 0,
            picked: Vec::new(),
        })
    }

    pub fn question_window(&self, front: &QuestionWindow) {
        for ops in &self.ops {
            if ops.unbounded_send(Op::Window(front.clone())).is_err() {
                log::debug!("the global shortcut portal thread has stopped");
            }
        }
    }
}

impl GlobalShortcut for Portal {
    type Handle = u64;

    fn register(&mut self, role: HotKeyRole, chord: Chord) -> Option<u64> {
        self.next += 1;
        let ticket = self.next;
        self.ops[role.index()]
            .unbounded_send(Op::Register {
                ticket,
                chord,
                start: Start::of(self.picked.contains(&role), ASK_AT_START),
            })
            .ok()?;
        Some(ticket)
    }

    fn unregister(&mut self, role: HotKeyRole, _: u64) {
        if self.ops[role.index()]
            .unbounded_send(Op::Unregister)
            .is_err()
        {
            log::debug!("the global shortcut portal thread has stopped");
        }
    }
}

const fn shortcut_id(role: HotKeyRole) -> &'static str {
    match role {
        HotKeyRole::Little => "little-ardia",
        HotKeyRole::Search => "search-with-little-ardia",
    }
}

const fn description(role: HotKeyRole) -> &'static str {
    match role {
        HotKeyRole::Little => "New Little Ardia Window",
        HotKeyRole::Search => "Search with Little Ardia",
    }
}

const fn gnome_app(role: HotKeyRole) -> &'static str {
    match role {
        HotKeyRole::Little => "dev.ardia.Shortcuts.Little",
        HotKeyRole::Search => "dev.ardia.Shortcuts.Search",
    }
}

fn is_gnome(desktops: &str) -> bool {
    desktops
        .split(':')
        .any(|desktop| desktop.eq_ignore_ascii_case("GNOME"))
}

fn key_name(keysym: u32) -> Option<String> {
    let name = xkeysym::Keysym::new(keysym).name()?;
    Some(name.strip_prefix("XK_").unwrap_or(name).to_owned())
}

pub fn trigger(chord: Chord) -> Option<String> {
    let has = |bit: u32| chord.modifiers & bit != 0;
    let mut parts: Vec<String> = [
        (global_hotkey::MOD_COMMAND, "CTRL"),
        (global_hotkey::MOD_OPTION, "ALT"),
        (global_hotkey::MOD_SHIFT, "SHIFT"),
        (global_hotkey::MOD_CONTROL, "LOGO"),
    ]
    .into_iter()
    .filter(|(bit, _)| has(*bit))
    .map(|(_, name)| name.to_owned())
    .collect();
    parts.push(key_name(chord.key_code)?);
    Some(parts.join("+"))
}

async fn bind(
    portal: &GlobalShortcuts,
    role: HotKeyRole,
    id: &str,
    preferred: Option<&str>,
    window: Option<&WindowIdentifier>,
) -> ashpd::Result<Option<Session<GlobalShortcuts>>> {
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    let shortcut = NewShortcut::new(id, description(role)).preferred_trigger(preferred);
    let ours = |shortcuts: &[Shortcut]| shortcuts.iter().any(|shortcut| shortcut.id() == id);
    let answer = portal
        .bind_shortcuts(
            &session,
            &[shortcut],
            window,
            BindShortcutsOptions::default(),
        )
        .await?
        .response();
    let bound = match answer {
        Ok(bound) => ours(bound.shortcuts()),
        Err(_) => portal
            .list_shortcuts(&session, ListShortcutsOptions::default())
            .await?
            .response()
            .is_ok_and(|listed| ours(listed.shortcuts())),
    };
    if bound {
        return Ok(Some(session));
    }
    close(&session).await;
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Introduced {
    Taken,
    Refused,
    NotThereYet,
}

fn introduced(problem: Option<&str>) -> Introduced {
    match problem {
        None => Introduced::Taken,
        Some(
            "org.freedesktop.DBus.Error.TimedOut"
            | "org.freedesktop.DBus.Error.Timeout"
            | "org.freedesktop.DBus.Error.NoReply",
        ) => Introduced::NotThereYet,
        Some(_) => Introduced::Refused,
    }
}

async fn introduce(connection: &zbus::Connection, name: &str) -> zbus::Result<Introduced> {
    let options = std::collections::HashMap::<&str, ashpd::zvariant::Value>::new();
    let answer = connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(name, options),
        )
        .await;
    match answer {
        Ok(_) => Ok(introduced(None)),
        Err(zbus::Error::MethodError(problem, detail, _)) => {
            log::info!("the desktop portal didn't take the name {name}: {problem} {detail:?}");
            Ok(introduced(Some(problem.as_str())))
        }
        Err(problem) => Err(problem),
    }
}

async fn connect(role: HotKeyRole, gnome: bool) -> ashpd::Result<(GlobalShortcuts, bool)> {
    if !gnome {
        return Ok((GlobalShortcuts::new().await?, false));
    }
    for _ in 0..PORTAL_TRIES {
        let connection = zbus::Connection::session().await?;
        match introduce(&connection, gnome_app(role)).await? {
            Introduced::Taken => {
                let portal = GlobalShortcuts::with_connection(connection).await?;
                return Ok((portal, true));
            }
            Introduced::Refused => return Ok((GlobalShortcuts::new().await?, false)),
            Introduced::NotThereYet => {}
        }
    }
    Err(ashpd::Error::NoResponse)
}

async fn close(session: &Session<GlobalShortcuts>) {
    if let Err(problem) = session.close().await {
        log::debug!("the global shortcut portal didn't close a session: {problem}");
    }
}

async fn release(bound: &mut Bound) {
    if let Some(live) = bound.take() {
        close(&live.session).await;
    }
}

fn activation_token(
    options: &std::collections::HashMap<String, ashpd::zvariant::OwnedValue>,
) -> Option<String> {
    let token = <&str>::try_from(options.get("activation_token")?).ok()?;
    (!token.is_empty()).then(|| token.to_owned())
}

pub fn key_signal(message: &zbus::Message) -> Option<KeySignal> {
    let body = message.body();
    match message.header().member()?.as_str() {
        "Activated" => {
            let press: Activated = body.deserialize().ok()?;
            Some(KeySignal {
                session: press.session_handle().as_str().to_owned(),
                id: press.shortcut_id().to_owned(),
                down: true,
                token: activation_token(press.options()),
            })
        }
        "Deactivated" => {
            let release: Deactivated = body.deserialize().ok()?;
            Some(KeySignal {
                session: release.session_handle().as_str().to_owned(),
                id: release.shortcut_id().to_owned(),
                down: false,
                token: None,
            })
        }
        _ => None,
    }
}

pub fn admit(presses: &mut Presses, role: HotKeyRole, signal: &KeySignal) -> bool {
    if signal.down {
        presses.pressed(role)
    } else {
        presses.released(role);
        false
    }
}

async fn refuse_everything(
    coordinator: &Weak<AppCoordinator>,
    role: HotKeyRole,
    mut waiting: impl Stream<Item = Op> + Unpin,
) {
    while let Some(op) = waiting.next().await {
        if let Op::Register { ticket, .. } = op {
            hop(coordinator, move |app| revoked(app, role, ticket));
        }
    }
}

async fn serve(
    coordinator: Weak<AppCoordinator>,
    role: HotKeyRole,
    answers: Arc<Answers>,
    turns: Arc<futures::lock::Mutex<()>>,
    mut waiting: UnboundedReceiver<Op>,
) {
    let mut window: Option<QuestionWindow> = None;
    let first = loop {
        match waiting.next().await {
            Some(Op::Window(front)) => window = Some(front),
            Some(Op::Unregister) => {}
            Some(register) => break register,
            None => return,
        }
    };
    let gnome = is_gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default());
    let mut in_order = match gnome {
        true => None,
        false => Some(turns.lock().await),
    };
    let mut waiting = futures::stream::iter([first]).chain(waiting);
    let (portal, asks) = match connect(role, gnome).await {
        Ok(connected) => connected,
        Err(problem) => {
            drop(in_order.take());
            log::info!("the desktop has no global shortcuts portal: {problem}");
            return refuse_everything(&coordinator, role, waiting).await;
        }
    };
    let mut keys = match portal.receive_all_signals().await {
        Ok(signals) => signals,
        Err(problem) => {
            drop(in_order.take());
            log::info!("the global shortcuts portal didn't report presses: {problem}");
            return refuse_everything(&coordinator, role, waiting).await;
        }
    };
    let mut bound: Bound = None;
    let mut presses = Presses::default();
    let mut wanted: Option<Wanted> = None;
    loop {
        match futures::future::select(waiting.next(), keys.next()).await {
            Either::Left((Some(op), _)) => {
                match op {
                    Op::Window(front) => window = Some(front),
                    Op::Unregister => {
                        release(&mut bound).await;
                        presses.forget(role);
                        wanted = None;
                    }
                    Op::Register {
                        ticket,
                        chord,
                        start,
                    } => {
                        release(&mut bound).await;
                        presses.forget(role);
                        wanted = Some(Wanted {
                            ticket,
                            chord,
                            start,
                        });
                    }
                }
                if let Some(want) = wanted.take() {
                    wanted = claim(
                        &portal,
                        &coordinator,
                        role,
                        asks.then_some((&*answers, &*turns)),
                        want,
                        window.as_ref(),
                        &mut bound,
                    )
                    .await;
                    drop(in_order.take());
                }
            }
            Either::Right((Some(message), _)) => {
                let Some(signal) = key_signal(&message) else {
                    continue;
                };
                let live = bound
                    .as_ref()
                    .map(|live| (live.ticket, live.path.as_str(), live.id.as_str()));
                let Some(ticket) = ticket_for(live, &signal) else {
                    continue;
                };
                if admit(&mut presses, role, &signal) {
                    let token = signal.token;
                    hop(&coordinator, move |app| pressed(app, role, ticket, token));
                }
            }
            Either::Left((None, _)) | Either::Right((None, _)) => return,
        }
    }
}

async fn claim(
    portal: &GlobalShortcuts,
    coordinator: &Weak<AppCoordinator>,
    role: HotKeyRole,
    asking: Option<(&Answers, &futures::lock::Mutex<()>)>,
    want: Wanted,
    window: Option<&QuestionWindow>,
    bound: &mut Bound,
) -> Option<Wanted> {
    let ticket = want.ticket;
    let refuse = || hop(coordinator, move |app| revoked(app, role, ticket));
    let preferred = trigger(want.chord);
    let asked = asking.map(|(answers, _)| answers).zip(preferred.as_deref());
    if let Some((answers, key)) = asked {
        let answer = answers.get(shortcut_id(role));
        match step(answer.as_ref(), key, window.is_some(), want.start) {
            Step::Bind => {}
            Step::WaitForWindow => return Some(want),
            Step::LeaveOff => {
                refuse();
                return None;
            }
        }
    }
    let may_ask = asked.is_some_and(|(answers, key)| {
        answers
            .get(shortcut_id(role))
            .is_none_or(|answer| !answer.allowed || answer.trigger != key)
    });
    let _turn = match asking.filter(|_| may_ask) {
        Some((_, turns)) => Some(turns.lock().await),
        None => None,
    };
    let parent = match window {
        Some(front) if asked.is_some() => front.clone().await,
        _ => None,
    };
    let parent = parent.as_deref().and_then(|parent| parent.downcast_ref());
    let id = match asked {
        Some((_, key)) => format!("{}:{key}", shortcut_id(role)),
        None => shortcut_id(role).to_owned(),
    };
    match bind(portal, role, &id, preferred.as_deref(), parent).await {
        Ok(session) => {
            if let Some((answers, key)) = asked {
                let answer = Answer {
                    trigger: key.to_owned(),
                    allowed: session.is_some(),
                };
                answers.remember(shortcut_id(role), answer);
            }
            *bound = session.and_then(|session| {
                Some(Live {
                    ticket,
                    path: session_path(&session)?,
                    id,
                    session,
                })
            });
        }
        Err(problem) => log::info!("the global shortcuts portal refused a shortcut: {problem}"),
    }
    if bound.is_none() {
        refuse();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        KeySignal, activation_token, admit, gnome_app, is_gnome, key_signal, shortcut_id,
        ticket_for,
    };
    use crate::global_hotkey::registry::Presses;
    use crate::global_hotkey::search::HotKeyRole;
    use ashpd::zbus;
    use ashpd::zvariant::{ObjectPath, OwnedValue, Str, Value};

    const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_7/new";

    fn sent(name: &str, role: HotKeyRole, at: u64) -> zbus::Message {
        let options = std::collections::HashMap::from([("activation_token", Value::from("xdg"))]);
        let session = ObjectPath::try_from(SESSION).expect("a session path");
        zbus::Message::signal(
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.GlobalShortcuts",
            name,
        )
        .and_then(|signal| signal.build(&(session, shortcut_id(role), at, options)))
        .expect("a portal signal")
    }

    fn signal(role: HotKeyRole, down: bool) -> KeySignal {
        KeySignal {
            session: SESSION.to_owned(),
            id: shortcut_id(role).to_owned(),
            down,
            token: down.then(|| "xdg".to_owned()),
        }
    }

    fn fires(messages: &[zbus::Message]) -> Vec<bool> {
        let mut presses = Presses::default();
        messages
            .iter()
            .map(|message| {
                let signal = key_signal(message).expect("a key signal");
                let role = HotKeyRole::ALL
                    .into_iter()
                    .find(|role| shortcut_id(*role) == signal.id)
                    .expect("our shortcut");
                admit(&mut presses, role, &signal)
            })
            .collect()
    }

    #[test]
    fn every_press_fires_on_a_desktop_that_sends_zero_for_every_time() {
        use HotKeyRole::Search;
        let press = || sent("Activated", Search, 0);
        let release = || sent("Deactivated", Search, 0);
        assert_eq!(
            fires(&[press(), release(), press(), release(), press()]),
            [true, false, true, false, true]
        );
        assert_eq!(
            fires(&[press(), press(), press(), release(), press()]),
            [true, false, false, false, true],
            "a held key still counts as one press"
        );
    }

    #[test]
    fn overlapping_presses_fire_in_the_order_they_arrive_whatever_their_times_say() {
        use HotKeyRole::{Little, Search};
        for times in [[0; 5], [1, 2, 3, 4, 5], [5, 4, 3, 2, 1]] {
            let messages = [
                sent("Activated", Little, times[0]),
                sent("Activated", Search, times[1]),
                sent("Deactivated", Search, times[2]),
                sent("Deactivated", Little, times[3]),
                sent("Activated", Search, times[4]),
            ];
            assert_eq!(fires(&messages), [true, true, false, false, true]);
        }
    }

    #[test]
    fn only_presses_and_releases_are_read_from_the_portal() {
        for role in HotKeyRole::ALL {
            assert_eq!(
                key_signal(&sent("Activated", role, 7)),
                Some(signal(role, true))
            );
            assert_eq!(
                key_signal(&sent("Deactivated", role, 7)),
                Some(signal(role, false))
            );
            assert_eq!(key_signal(&sent("ShortcutsChanged", role, 7)), None);
        }
    }

    #[test]
    fn a_signal_from_a_replaced_session_never_reaches_the_new_binding() {
        let current = signal(HotKeyRole::Little, true);
        let live = Some((9, current.session.as_str(), current.id.as_str()));
        assert_eq!(ticket_for(live, &current), Some(9));
        let stale = KeySignal {
            session: "/org/freedesktop/portal/desktop/session/1_7/old".to_owned(),
            ..current.clone()
        };
        assert_eq!(
            ticket_for(live, &stale),
            None,
            "a buffered press from the old session must not open Little Ardia"
        );
        let old_key = KeySignal {
            id: format!("{}:ALT+a", current.id),
            ..current.clone()
        };
        assert_eq!(
            ticket_for(live, &old_key),
            None,
            "a press of the key before"
        );
        assert_eq!(ticket_for(None, &current), None);
    }

    #[test]
    fn the_activation_token_is_read_from_the_press_options() {
        let options = std::collections::HashMap::from([(
            "activation_token".to_owned(),
            OwnedValue::from(Str::from("xdg-token")),
        )]);
        assert_eq!(activation_token(&options).as_deref(), Some("xdg-token"));
        let empty = std::collections::HashMap::from([(
            "activation_token".to_owned(),
            OwnedValue::from(Str::from("")),
        )]);
        assert_eq!(activation_token(&empty), None);
        assert_eq!(activation_token(&std::collections::HashMap::new()), None);
    }

    #[test]
    fn gnome_gets_a_name_it_accepts_for_each_shortcut() {
        for role in HotKeyRole::ALL {
            assert!(ashpd::AppID::try_from(gnome_app(role)).is_ok());
        }
        assert_ne!(gnome_app(HotKeyRole::Little), gnome_app(HotKeyRole::Search));
        assert!(is_gnome("ubuntu:GNOME") && is_gnome("GNOME"));
        assert!(!is_gnome("KDE") && !is_gnome("") && !is_gnome("X-Cinnamon"));
    }

    #[test]
    fn a_slow_portal_is_asked_again_and_a_refusal_is_not() {
        use super::{Introduced, introduced};
        assert_eq!(introduced(None), Introduced::Taken);
        for slow in [
            "org.freedesktop.DBus.Error.TimedOut",
            "org.freedesktop.DBus.Error.NoReply",
        ] {
            assert_eq!(introduced(Some(slow)), Introduced::NotThereYet, "{slow}");
        }
        for no in [
            "org.freedesktop.DBus.Error.UnknownMethod",
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.freedesktop.DBus.Error.Spawn.ServiceNotFound",
            "org.freedesktop.portal.Error.NotAllowed",
            "org.freedesktop.portal.Error.Failed",
        ] {
            assert_eq!(introduced(Some(no)), Introduced::Refused, "{no}");
        }
    }
}
