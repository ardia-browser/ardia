use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Weak};
use std::time::Duration;

use futures_lite::StreamExt;
use oo7::zbus::{self, Connection, MessageStream, zvariant::Value};
use parking_lot::Mutex;
use state::settings::Settings;
use state::unread::{Unread, is_unread_shown, origin_host, unread_in_title};

use crate::clock::Clock;
use crate::coordinator::AppCoordinator;

const SEND_GAP: Duration = Duration::from_millis(250);
const BUS_TIMEOUT: Duration = Duration::from_secs(3);
const RETRIES: u32 = 6;
const UNKNOWN: i64 = -1;
const DOCK: &str = "com.canonical.Unity";

#[derive(Default, Clone)]
pub(crate) struct Launcher(Arc<Mutex<Badges>>);

#[derive(Default)]
struct Badges {
    windows: HashMap<i64, (String, String, i64)>,
    wanted: HashMap<String, i64>,
    sent: HashMap<String, i64>,
    bus: Option<Connection>,
    sending: bool,
    failures: u32,
    dock_starts: u64,
    #[cfg(test)]
    address: Option<String>,
}

impl Badges {
    fn note(&mut self, event: &serde_json::Value) {
        let Some(window) = event["window"].as_i64() else {
            return;
        };
        self.windows.remove(&window);
        let (Some(desktop), Some(origin), Some(mut count)) = (
            event["desktop"].as_str(),
            event["origin"].as_str(),
            event["count"].as_i64(),
        ) else {
            return;
        };
        if desktop.len() > 255
            || !desktop.ends_with(".desktop")
            || !desktop
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return;
        }
        if count == 0
            && let Some(title) = event["title"].as_str()
            && let Some(host) = origin_host(origin)
            && let Some(Unread::Count(label)) = unread_in_title(title, &host)
        {
            count = label.trim_end_matches('+').parse().unwrap_or(0);
        }
        if count > 0 {
            self.windows
                .insert(window, (desktop.into(), origin.into(), count));
        }
    }

    fn refresh(&mut self, settings: &Settings) {
        if self.bus.as_ref().is_some_and(Connection::is_closed) {
            self.bus = None;
            self.sent.clear();
        }
        self.wanted.clear();
        for (desktop, origin, count) in self.windows.values() {
            if is_unread_shown(settings, origin) {
                let current = self.wanted.entry(desktop.clone()).or_default();
                *current = (*current).max(*count);
            }
        }
    }

    fn pending(&self) -> Vec<(String, i64)> {
        let wanted = |key: &String| self.wanted.get(key).copied().unwrap_or(0);
        let cleared = self.sent.keys().filter(|key| wanted(key) == 0);
        cleared
            .chain(self.wanted.keys())
            .filter(|key| self.sent.get(*key).copied().unwrap_or(0) != wanted(key))
            .map(|key| (key.clone(), wanted(key)))
            .collect()
    }

    fn note_sent(&mut self, desktop: String, count: i64, dock_starts: u64) {
        if dock_starts != self.dock_starts {
            self.sent.insert(desktop, UNKNOWN);
        } else if count == 0 {
            self.sent.remove(&desktop);
        } else {
            self.sent.insert(desktop, count);
        }
    }
}

async fn within<T>(clock: &Clock, work: impl Future<Output = T>) -> Option<T> {
    let timeout = async {
        let _ = clock.sleep("ardia-launcher-badge", BUS_TIMEOUT).await;
        None
    };
    futures_lite::future::or(async { Some(work.await) }, timeout).await
}

impl Launcher {
    pub(crate) fn update(&self, app: &AppCoordinator, event: Option<&serde_json::Value>) {
        {
            let mut badges = self.0.lock();
            if let Some(event) = event {
                badges.note(event);
            }
            badges.refresh(&app.store.snapshot().settings);
        }
        self.start(app);
    }

    fn start(&self, app: &AppCoordinator) {
        let mut badges = self.0.lock();
        if !badges.sending && !badges.pending().is_empty() {
            badges.sending = true;
            drop(badges);
            app.spawn(self.clone().publish(app.clock(), app.weak()));
        }
    }

    async fn publish(self, clock: Clock, app: Weak<AppCoordinator>) {
        loop {
            let (pending, bus) = {
                let mut badges = self.0.lock();
                let pending = badges.pending();
                if pending.is_empty() {
                    badges.sending = false;
                    return;
                }
                (pending, badges.bus.take())
            };
            let bus = match bus.filter(|bus| !bus.is_closed()) {
                Some(bus) => Some(bus),
                None => within(&clock, self.connect(&app))
                    .await
                    .and_then(Result::ok),
            };
            let sent = match &bus {
                Some(bus) => self.send_all(&clock, bus, pending).await,
                None => false,
            };
            let pause = if sent {
                let mut badges = self.0.lock();
                badges.failures = 0;
                badges.bus = bus;
                SEND_GAP
            } else {
                if let Some(bus) = bus {
                    let _ = within(&clock, bus.close()).await;
                }
                let mut badges = self.0.lock();
                badges.sent.clear();
                if badges.failures == RETRIES {
                    badges.failures = 0;
                    badges.sending = false;
                    return;
                }
                badges.failures += 1;
                Duration::from_secs(1 << (badges.failures - 1))
            };
            let _ = clock.sleep("ardia-launcher-badge", pause).await;
        }
    }

    async fn send_all(&self, clock: &Clock, bus: &Connection, pending: Vec<(String, i64)>) -> bool {
        for (desktop, count) in pending {
            let dock_starts = self.0.lock().dock_starts;
            let sent = within(clock, send(bus, &desktop, count)).await;
            if !matches!(sent, Some(Ok(()))) {
                return false;
            }
            self.0.lock().note_sent(desktop, count, dock_starts);
        }
        true
    }

    async fn connect(&self, app: &Weak<AppCoordinator>) -> zbus::Result<Connection> {
        #[cfg(test)]
        let address = self.0.lock().address.clone();
        #[cfg(not(test))]
        let address: Option<String> = None;
        let bus = match address {
            Some(address) => {
                zbus::connection::Builder::address(address.as_str())?
                    .build()
                    .await?
            }
            None => Connection::session().await?,
        };
        let starts = dock_starts(&bus).await?;
        if let Some(running) = app.upgrade() {
            let app = app.clone();
            running.spawn(self.clone().follow_dock(starts, move |launcher| {
                let app = app.upgrade();
                if let Some(app) = &app {
                    launcher.start(app);
                }
                app.is_some()
            }));
        }
        Ok(bus)
    }

    async fn follow_dock(self, mut starts: MessageStream, resend: impl Fn(&Launcher) -> bool) {
        while let Some(Ok(message)) = starts.next().await {
            let Ok((_, _, owner)) = message.body().deserialize::<(String, String, String)>() else {
                continue;
            };
            if owner.is_empty() {
                continue;
            }
            {
                let mut badges = self.0.lock();
                badges.dock_starts += 1;
                badges.sent.values_mut().for_each(|sent| *sent = UNKNOWN);
            }
            if !resend(&self) {
                return;
            }
        }
    }
}

async fn dock_starts(bus: &Connection) -> zbus::Result<MessageStream> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg(0, DOCK)?
        .build();
    MessageStream::for_match_rule(rule, bus, None).await
}

async fn send(bus: &Connection, desktop: &str, count: i64) -> zbus::Result<()> {
    let properties = HashMap::from([
        ("count", Value::from(count)),
        ("count-visible", Value::from(count > 0)),
    ]);
    bus.emit_signal(
        None::<&str>,
        "/com/canonical/Unity/LauncherEntry/Ardia",
        "com.canonical.Unity.LauncherEntry",
        "Update",
        &(format!("application://{desktop}"), properties),
    )
    .await
}

#[cfg(test)]
#[path = "launcher_tests.rs"]
mod tests;
