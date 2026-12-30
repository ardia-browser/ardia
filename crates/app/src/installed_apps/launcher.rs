use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use oo7::zbus::{self, Connection, zvariant::Value};
use parking_lot::Mutex;
use state::settings::Settings;
use state::unread::{Unread, is_unread_shown, origin_host, unread_in_title};

use crate::coordinator::AppCoordinator;

#[derive(Default, Clone)]
pub(crate) struct Launcher(Arc<Mutex<Badges>>);

#[derive(Default)]
struct Badges {
    windows: HashMap<i64, (String, String, i64)>,
    wanted: HashMap<String, i64>,
    sent: HashMap<String, i64>,
    bus: Option<Connection>,
    sending: bool,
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

    fn next(&self) -> Option<(String, i64)> {
        self.sent.keys().chain(self.wanted.keys()).find_map(|key| {
            let count = self.wanted.get(key).copied().unwrap_or(0);
            (self.sent.get(key).copied().unwrap_or(0) != count).then(|| (key.clone(), count))
        })
    }
}

impl Launcher {
    pub(crate) fn update(&self, app: &AppCoordinator, event: Option<&serde_json::Value>) {
        let mut badges = self.0.lock();
        if let Some(event) = event {
            badges.note(event);
        }
        badges.refresh(&app.store.snapshot().settings);
        if !badges.sending && badges.next().is_some() {
            badges.sending = true;
            drop(badges);
            app.spawn(self.clone().publish(app.clock()));
        }
    }

    async fn publish(self, clock: crate::clock::Clock) {
        loop {
            let (desktop, count, bus) = {
                let mut badges = self.0.lock();
                let Some((desktop, count)) = badges.next() else {
                    badges.sending = false;
                    return;
                };
                (desktop, count, badges.bus.take())
            };
            let update = async {
                let bus = match bus.filter(|bus| !bus.is_closed()) {
                    Some(bus) => bus,
                    None => Connection::session().await.ok()?,
                };
                send(&bus, &desktop, count).await.ok()?;
                Some(bus)
            };
            let timeout = async {
                let _ = clock
                    .sleep("ardia-launcher-badge", Duration::from_secs(3))
                    .await;
                None
            };
            let bus = futures_lite::future::or(update, timeout).await;
            let mut badges = self.0.lock();
            badges.bus = bus;
            if badges.bus.is_none() {
                badges.sent.clear();
                badges.sending = false;
                return;
            }
            if count == 0 {
                badges.sent.remove(&desktop);
            } else {
                badges.sent.insert(desktop, count);
            }
        }
    }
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
