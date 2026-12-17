use std::collections::HashMap;

use super::*;
use crate::control_ops::table::Done;
use crate::control_scope::PerScope;
use ardia_state::{TabId, WindowId};

#[derive(Default)]
struct Destination {
    window: Option<WindowId>,
    last: Option<TabId>,
    private: bool,
}

static CONTINUATIONS: PerScope<HashMap<u64, (String, Destination)>> = PerScope::new();

pub(crate) fn forget(connection: u64) {
    CONTINUATIONS.each(|entries| entries.remove(&connection));
}

fn destination(connection: u64, params: &Value) -> Result<Destination, ControlError> {
    let bad = || ControlError::new("bad_request", "Invalid launch continuation.");
    let private = params["private"].as_bool().ok_or_else(bad)?;
    let Some(token) = params.get("continuation") else {
        return Ok(Destination {
            private,
            ..Default::default()
        });
    };
    CONTINUATIONS.with(|entries| {
        let (key, dest) = entries.get(&connection).ok_or_else(bad)?;
        if token.as_str() != Some(key.as_str()) || dest.private != private {
            return Err(bad());
        }
        entries
            .remove(&connection)
            .map(|(_, dest)| dest)
            .ok_or_else(bad)
    })
}

pub(crate) fn receive(app: &AppCoordinator, connection: u64, params: Value, done: Done) {
    let legacy = params.get("more").is_none();
    let checked = (|| {
        app.control_admits(connection, OPEN_WINDOW)?;
        if !legacy && connection != 0 && !app.control_connection_instance(connection) {
            return Err(ControlError::new(
                "refused",
                "Only another Ardia can continue a launch.",
            ));
        }
        if let Some(error) = crate::control_methods::params_problem(
            OPEN_WINDOW,
            &params,
            if legacy {
                &["private", "urls"]
            } else {
                &["private", "urls", "more", "continuation"]
            },
        ) {
            return Err(error);
        }
        let more = !legacy
            && params["more"]
                .as_bool()
                .ok_or_else(|| ControlError::new("bad_request", "Expected a boolean more flag."))?;
        let urls = launch_urls(
            OPEN_WINDOW,
            &params,
            more || params.get("continuation").is_some(),
        )?;
        let dest = if legacy && params.get("private").is_none() {
            Destination::default()
        } else {
            destination(connection, &params)?
        };
        Ok((more, urls, dest))
    })();
    let (more, urls, destination) = match checked {
        Ok(fields) => fields,
        Err(error) => return done(Err(error)),
    };
    let weak = app.weak();
    app.hold_quit_for_a_decision();
    app.spawn(crate::request_ticket::carried(
        crate::request_ticket::current(),
        async move {
            let Some(app) = weak.upgrade() else { return };
            let answer = destination
                .deliver(&app, connection, urls, more, legacy)
                .await;
            app.release_quit_for_a_decision();
            done(answer);
        },
    ));
}

async fn allows_link(app: &AppCoordinator, url: &str) -> Result<bool, ControlError> {
    let source = ardia_state::air_traffic::LinkSource::default();
    if matches!(
        app.store().snapshot().route_link(url, &source).by,
        Some(ardia_state::air_traffic::RoutedBy::Rule(_))
    ) {
        return Ok(true);
    }
    let (send, recv) = futures::channel::oneshot::channel();
    app.decide_link_then(url.to_owned(), source, move |_, verdict| {
        let _ = send.send(!matches!(
            verdict,
            Some(crate::control_decide::LinkVerdict::Drop)
        ));
    });
    recv.await
        .map_err(|_| ControlError::new("failed", "The link decision was interrupted."))
}

impl Destination {
    async fn deliver(
        mut self,
        app: &AppCoordinator,
        connection: u64,
        urls: Vec<String>,
        more: bool,
        legacy: bool,
    ) -> Result<Value, ControlError> {
        let search = app.store().snapshot().default_search_engine().url;
        let mut accepted = Vec::new();
        if app.is_shutting_down() {
            return Err(ControlError::new("failed", QUITTING));
        }
        app.control_admits(connection, OPEN_WINDOW)?;
        if urls.is_empty() {
            if self.private {
                self.dispatch(app, None, true)?;
            } else {
                app.open_home_window_now(None);
            }
            ardia_telemetry::counts::count(WINDOWS_OPENED);
        }
        let empty = urls.is_empty();
        let mut admitted = empty;
        for (index, input) in urls.into_iter().enumerate() {
            let Some(mut url) = launch_window_target(&input, &search) else {
                continue;
            };
            app.control_admits(connection, OPEN_WINDOW)?;
            admitted = true;
            if !self.private {
                let profile = self.window.as_ref().and_then(|id| {
                    app.store()
                        .snapshot()
                        .window(id.as_str())
                        .map(|w| w.profile_id.clone())
                });
                let ask = OpeningAsk {
                    url: url.clone(),
                    via: if self.window.is_some() {
                        "newTab"
                    } else {
                        "external"
                    },
                    window: self.window.clone(),
                    profile,
                    tab: None,
                };
                let (send, recv) = futures::channel::oneshot::channel();
                app.decide_opening_then(ask, move |_, verdict| {
                    let _ = send.send(verdict);
                });
                let verdict = recv.await.map_err(|_| {
                    ControlError::new("failed", "The opening decision was interrupted.")
                })?;
                let Some(target) = admitted_first(url, verdict) else {
                    continue;
                };
                url = target;
                if !is_settings_link(&url) && !allows_link(app, &url).await? {
                    continue;
                }
                app.control_admits(connection, OPEN_WINDOW)?;
            }
            if app.is_shutting_down() {
                return Err(ControlError::new("failed", QUITTING));
            }
            if !app.opened_as_settings(&url) {
                let first = self.window.is_none();
                self.dispatch(app, Some(url), true)?;
                if first {
                    ardia_telemetry::counts::count(WINDOWS_OPENED);
                }
            }
            accepted.push(index);
        }
        if legacy {
            if !admitted {
                return Err(ControlError::new("bad_request", "that url can't be opened"));
            }
            return Ok(json!({"opened":empty || !accepted.is_empty(),"links":accepted.len()}));
        }
        let mut reply = json!({"accepted": accepted});
        if more {
            let key = uuid::Uuid::new_v4().to_string();
            reply["continuation"] = json!(key);
            CONTINUATIONS.with(|entries| entries.insert(connection, (key, self)));
            if !app.control_connection_live(connection) {
                forget(connection);
            }
        }
        Ok(reply)
    }

    fn dispatch(
        &mut self,
        app: &AppCoordinator,
        url: Option<String>,
        decided: bool,
    ) -> Result<(), ControlError> {
        let kind = if self.private {
            WindowKind::Incognito
        } else {
            WindowKind::Main
        };
        if let Some(id) = &self.window
            && app
                .store()
                .snapshot()
                .window(id.as_str())
                .is_none_or(|w| w.kind != kind)
        {
            return Err(ControlError::new("no_window", "The launch window closed."));
        }
        let action = match &self.window {
            None => Action::OpenWindow {
                kind,
                profile: None,
                url,
                frame: None,
            },
            Some(window) => Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url,
                    background: true,
                    after: self.last.clone(),
                    ..NewTab::default()
                },
            },
        };
        let outcome = if decided {
            crate::control_decide::passing_gate(|| app.dispatch_action(action))
        } else {
            app.dispatch_action(action)
        }
        .map_err(|error| ControlError::new("failed", error.to_string()))?;
        if self.window.is_none() {
            self.window = Some(
                outcome
                    .window
                    .ok_or_else(|| ControlError::new("failed", "No window opened."))?,
            );
        }
        self.last = outcome.tab.or(self.last.take());
        Ok(())
    }
}

pub(super) fn open_window(
    app: &AppCoordinator,
    private: bool,
    targets: Vec<String>,
) -> Result<(), ControlError> {
    let mut dest = Destination {
        private,
        ..Default::default()
    };
    let mut targets = targets.into_iter();
    dest.dispatch(app, targets.next(), true)?;
    for url in targets {
        dest.dispatch(app, Some(url), false)?;
    }
    Ok(())
}
