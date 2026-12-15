pub mod radial;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, Weak};

#[cfg(any(test, target_os = "macos"))]
use ardia_state::Action;
use ardia_state::commands::Command;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, TabId, WindowId};
use serde_json::{Value, json};

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;
#[cfg(any(test, target_os = "macos"))]
use crate::coordinator::ShellEffect;
pub use radial::{GestureAction, Point, RadialMenu};

pub const LOST_RELEASE_SECONDS: f64 = 0.5;
pub const STALE_REPLAY_SECONDS: f64 = 1.0;
pub const RELEASE_WATCH_SECONDS: f64 = 0.25;
const TAB_COMMANDS: [&str; 4] = ["back", "forward", "reload", "closeTab"];
const LITTLE_ARDIA_IGNORES: [&str; 1] = ["newTab"];
const DEVICE_INDEPENDENT_FLAGS: u64 = 0xffff_0000;
const CAPS_LOCK: u64 = 1 << 16;
const NUMERIC_PAD: u64 = 1 << 21;
const FUNCTION: u64 = 1 << 23;

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn modifiers_allow(flags: u64) -> bool {
    flags & DEVICE_INDEPENDENT_FLAGS & !(CAPS_LOCK | NUMERIC_PAD | FUNCTION) == 0
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Down,
    Dragged,
    Up,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub window: WindowId,
    pub tab: TabId,
    pub page: usize,
    pub kind: PageKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageKind {
    Regular,
    Drawn(ardia_ui::pages::PageKind),
    Little,
    Peek,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    None,
    Passed,
    Tracking,
    Menu,
    Cancelled,
    PageGone,
    Abandoned,
    Dropped(&'static str),
    Ran(&'static str),
}

impl Outcome {
    pub fn label(&self) -> String {
        match self {
            Outcome::None => "none".into(),
            Outcome::Passed => "passed".into(),
            Outcome::Tracking => "tracking".into(),
            Outcome::Menu => "menu".into(),
            Outcome::Cancelled => "cancelled".into(),
            Outcome::PageGone => "pageGone".into(),
            Outcome::Abandoned => "abandoned".into(),
            Outcome::Dropped(command) => format!("dropped:{command}"),
            Outcome::Ran(command) => (*command).into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Pass,
    Swallow,
    Show(RadialMenu),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Release {
    Pass,
    Cancelled,
    PageGone,
    Replay,
    Run { site: Site, action: GestureAction },
}

#[derive(Clone, Debug)]
struct Tracking {
    site: Site,
    at: Point,
    timestamp: f64,
    menu: RadialMenu,
    cancelled: bool,
    driven: bool,
    released_since: Option<f64>,
}

#[derive(Debug, Default)]
pub struct Tracker {
    tracking: Option<Tracking>,
    replays: Vec<(Kind, f64)>,
    outcome: Outcome,
}

impl Tracker {
    pub fn is_tracking(&self) -> bool {
        self.tracking.is_some()
    }

    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }

    pub fn site(&self) -> Option<&Site> {
        self.tracking.as_ref().map(|t| &t.site)
    }

    pub fn pressed(&self) -> Option<(Site, Point)> {
        self.tracking.as_ref().map(|t| (t.site.clone(), t.at))
    }

    pub fn clear(&mut self) {
        self.tracking = None;
        self.replays.clear();
    }

    pub fn queued_replays(&self) -> usize {
        self.replays.len()
    }

    pub fn lets_through(&mut self, kind: Kind, timestamp: f64) -> bool {
        self.replays
            .retain(|(_, queued)| (timestamp - queued).abs() <= STALE_REPLAY_SECONDS);
        match self.replays.first() {
            Some(&(queued, at)) if queued == kind && at == timestamp => {
                self.replays.remove(0);
                true
            }
            _ => false,
        }
    }

    pub fn press(
        &mut self,
        timestamp: f64,
        site: Option<Site>,
        at: Point,
        screen: Point,
        radius: f64,
        driven: bool,
    ) -> Verdict {
        self.tracking = None;
        self.replays
            .retain(|(_, queued)| timestamp - queued <= STALE_REPLAY_SECONDS);
        let Some(site) = site else {
            self.outcome = Outcome::Passed;
            return Verdict::Pass;
        };
        self.tracking = Some(Tracking {
            menu: RadialMenu::new(screen, radius, site.kind == PageKind::Little),
            site,
            at,
            timestamp,
            cancelled: false,
            driven,
            released_since: None,
        });
        self.outcome = Outcome::Tracking;
        Verdict::Swallow
    }

    pub fn drag(&mut self, screen: Point) -> Verdict {
        let Some(tracking) = self.tracking.as_mut() else {
            return Verdict::Pass;
        };
        if tracking.cancelled || !tracking.menu.update(screen) {
            return Verdict::Swallow;
        }
        Verdict::Show(tracking.menu)
    }

    pub fn release(
        &mut self,
        timestamp: f64,
        screen: Point,
        enabled: bool,
        still_there: impl FnOnce(&Site, Point) -> bool,
    ) -> Release {
        let Some(mut tracking) = self.tracking.take() else {
            return Release::Pass;
        };
        if tracking.cancelled || !enabled || !screen.x.is_finite() || !screen.y.is_finite() {
            self.outcome = Outcome::Cancelled;
            return Release::Cancelled;
        }
        if !still_there(&tracking.site, tracking.at) {
            self.outcome = Outcome::PageGone;
            return Release::PageGone;
        }
        tracking.menu.update(screen);
        if !tracking.menu.visible {
            self.outcome = Outcome::Menu;
            self.replays = vec![(Kind::Down, tracking.timestamp), (Kind::Up, timestamp)];
            return Release::Replay;
        }
        match tracking.menu.action() {
            Some(action) => Release::Run {
                site: tracking.site,
                action,
            },
            None => {
                self.outcome = Outcome::Cancelled;
                Release::Cancelled
            }
        }
    }

    pub fn ran(&mut self, action: GestureAction, ran: bool) {
        self.outcome = if ran {
            Outcome::Ran(action.command)
        } else {
            Outcome::Dropped(action.command)
        };
    }

    pub fn cancel(&mut self) -> bool {
        match self.tracking.as_mut() {
            Some(tracking) if !tracking.cancelled => {
                tracking.cancelled = true;
                true
            }
            _ => false,
        }
    }

    pub fn watch(&mut self, now: f64, right_button_down: bool) -> bool {
        let Some(tracking) = self.tracking.as_mut() else {
            return false;
        };
        if tracking.driven {
            return false;
        }
        if right_button_down {
            tracking.released_since = None;
            return false;
        }
        let Some(since) = tracking.released_since else {
            tracking.released_since = Some(now);
            return false;
        };
        if now - since <= LOST_RELEASE_SECONDS {
            return false;
        }
        self.tracking = None;
        self.outcome = Outcome::Abandoned;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Drop,
    Little,
    Regular { activate: bool, targeted: bool },
}

pub fn page_kind(state: &BrowserState, window: &WindowId, tab: &TabId) -> Option<PageKind> {
    let shown = state.window(window.as_str())?;
    let page = state.tab(tab.as_str())?;
    if !shown.kind.has_tabs() || page.window_id != *window {
        return None;
    }
    if let Some(peek) = state.shown_peek(window.as_str()) {
        return (peek.tab_id == *tab).then_some(PageKind::Peek);
    }
    if page.live.peek {
        return None;
    }
    Some(if shown.kind == WindowKind::LittleArdia {
        PageKind::Little
    } else if let Some(kind) = ardia_ui::pages::PageKind::of_tab(page) {
        let active = state.active_tab(window.as_str())?;
        if active.id != *tab
            && !state
                .split_of(active.id.as_str())
                .is_some_and(|split| split.contains(tab.as_str()))
        {
            return None;
        }
        PageKind::Drawn(kind)
    } else {
        PageKind::Regular
    })
}

fn allowed_in_little(command: &str) -> bool {
    !LITTLE_ARDIA_IGNORES.contains(&command)
        && Command::parse_id(command).is_some_and(|(command, _)| command.allowed_in_little_ardia())
}

pub fn route(state: &BrowserState, site: &Site, command: &str) -> Route {
    if page_kind(state, &site.window, &site.tab) != Some(site.kind) {
        return Route::Drop;
    }
    if site.kind == PageKind::Little {
        return if allowed_in_little(command) {
            Route::Little
        } else {
            Route::Drop
        };
    }
    let active = state.active_tab(site.window.as_str());
    let activate = site.kind != PageKind::Peek
        && active.map(|t| &t.id) != Some(&site.tab)
        && active
            .and_then(|active| state.split_of(active.id.as_str()))
            .is_some_and(|split| split.contains(site.tab.as_str()));
    Route::Regular {
        activate,
        targeted: TAB_COMMANDS.contains(&command),
    }
}

pub fn little_target(site: &Site, command: &str) -> (WindowId, Option<TabId>) {
    let tab = TAB_COMMANDS.contains(&command).then(|| site.tab.clone());
    (site.window.clone(), tab)
}

static TRACKER: PerScope<Tracker> = PerScope::new();

pub fn tracker<R>(run: impl FnOnce(&mut Tracker) -> R) -> R {
    TRACKER.with(run)
}

fn coordinator() -> &'static OnceLock<Weak<AppCoordinator>> {
    static COORDINATOR: OnceLock<Weak<AppCoordinator>> = OnceLock::new();
    &COORDINATOR
}

pub fn install(coordinator_ref: Weak<AppCoordinator>) {
    let first = coordinator().set(coordinator_ref).is_ok();
    #[cfg(target_os = "macos")]
    if first {
        mac::install();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = first;
}

pub fn shut_down() {
    #[cfg(target_os = "macos")]
    {
        if objc2::MainThreadMarker::new().is_some() {
            mac::shut_down();
        } else {
            tracker(Tracker::clear);
            crate::counted::main_queue::later_under(
                crate::counted::token(),
                std::time::Duration::ZERO,
                mac::shut_down,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    tracker(Tracker::clear);
}

pub fn cancel() {
    #[cfg(target_os = "macos")]
    {
        if objc2::MainThreadMarker::new().is_some() {
            mac::cancel();
            return;
        }
    }
    tracker(Tracker::cancel);
}

#[cfg(target_os = "macos")]
pub fn driving<R>(run: impl FnOnce() -> R) -> R {
    mac::driving(run)
}

#[cfg(not(target_os = "macos"))]
pub fn driving<R>(run: impl FnOnce() -> R) -> R {
    run()
}

pub fn test_report() -> Value {
    let (outcome, tracking, replays, site) = tracker(|tracker| {
        (
            tracker.outcome().label(),
            tracker.is_tracking(),
            tracker.queued_replays(),
            tracker
                .site()
                .map(|site| json!({ "window": site.window.as_str(), "tab": site.tab.as_str() })),
        )
    });
    #[cfg(target_os = "macos")]
    let menu = mac::menu_report();
    #[cfg(not(target_os = "macos"))]
    let menu = Value::Null;
    json!({
        "enabled": enabled(),
        "outcome": outcome,
        "tracking": tracking,
        "replays": replays,
        "site": site,
        "menu": menu,
    })
}

impl AppCoordinator {
    pub(crate) fn apply_mouse_gestures(&self, on: bool) {
        if ENABLED.swap(on, Ordering::AcqRel) == on {
            return;
        }
        log::info!("mouse gestures are {}", if on { "on" } else { "off" });
        if !on {
            cancel();
        }
    }

    #[cfg(any(test, target_os = "macos"))]
    pub(crate) fn run_mouse_gesture(&self, site: &Site, action: GestureAction) -> bool {
        let state = self.store().snapshot();
        let route = route(&state, site, action.command);
        match route {
            Route::Drop => return false,
            Route::Little => {
                let (window, tab) = little_target(site, action.command);
                if let Err(problem) = self.run_command_at(action.command, None, Some(window), tab) {
                    log::debug!("a mouse gesture's {} didn't run: {problem}", action.command);
                    return false;
                }
            }
            Route::Regular { activate, targeted } => {
                if activate
                    && let Err(problem) = self.dispatch_action(Action::ActivateTab {
                        tab: site.tab.clone(),
                    })
                {
                    log::debug!("a mouse gesture couldn't select its pane: {problem}");
                }
                let dismiss_peek = site.kind == PageKind::Peek
                    && (action.command == "closeTab"
                        || (action.command == "back"
                            && state.tab(site.tab.as_str()).is_some_and(|page| {
                                ardia_ui::content::nav_buttons::history_of(&state, page, self)
                                    .back_closes
                            })));
                if dismiss_peek {
                    if let Err(problem) = self.dispatch_action(Action::ClosePeek {
                        window: site.window.clone(),
                    }) {
                        log::debug!("a mouse gesture couldn't close Peek: {problem}");
                        return false;
                    }
                } else if action.command != "newTab" {
                    if let Err(problem) = self.run_command_at(
                        action.command,
                        None,
                        Some(site.window.clone()),
                        targeted.then(|| site.tab.clone()),
                    ) {
                        log::debug!("a mouse gesture's {} didn't run: {problem}", action.command);
                        return false;
                    }
                } else {
                    self.effect(ShellEffect::RunCommand {
                        window: site.window.clone(),
                        window_number: None,
                        command: action.command.to_owned(),
                        mouse_flags: None,
                    });
                }
            }
        }
        ardia_telemetry::counts::count(action.field);
        true
    }
}
