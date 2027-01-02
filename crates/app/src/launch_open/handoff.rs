use std::collections::HashMap;

use super::*;
use crate::control_ops::table::Done;
use crate::control_scope::PerScope;

#[derive(Default)]
struct Destination {
    progress: LaunchProgress,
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
    let checked = (|| {
        app.control_admits(connection, OPEN_WINDOW)?;
        if connection != 0 && !app.control_connection_instance(connection) {
            return Err(ControlError::new(
                "refused",
                "Only another Ardia can continue a launch.",
            ));
        }
        if let Some(error) = crate::control_methods::params_problem(
            OPEN_WINDOW,
            &params,
            &["private", "urls", "more", "continuation"],
        ) {
            return Err(error);
        }
        let more = params["more"]
            .as_bool()
            .ok_or_else(|| ControlError::new("bad_request", "Expected a boolean more flag."))?;
        let urls = launch_urls(
            OPEN_WINDOW,
            &params,
            more || params.get("continuation").is_some(),
        )?;
        let dest = destination(connection, &params)?;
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
            let answer = destination.deliver(&app, connection, urls, more).await;
            app.release_quit_for_a_decision();
            done(answer);
        },
    ));
}

pub(super) async fn allows_link(app: &AppCoordinator, url: &str) -> Result<bool, ControlError> {
    let source = state::air_traffic::LinkSource::default();
    if matches!(
        app.store().snapshot().route_link(url, &source).by,
        Some(state::air_traffic::RoutedBy::Rule(_))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DestinationStop {
    WindowClosed,
    ProfileChanged,
}

pub(super) fn destination_stop(
    private: bool,
    remembered_profile: Option<&ProfileId>,
    window: Option<(WindowKind, &ProfileId)>,
) -> Option<DestinationStop> {
    let expected = if private {
        WindowKind::Incognito
    } else {
        WindowKind::Main
    };
    let Some((kind, current_profile)) = window else {
        return Some(DestinationStop::WindowClosed);
    };
    if kind != expected {
        return Some(DestinationStop::WindowClosed);
    }
    if !private && remembered_profile != Some(current_profile) {
        return Some(DestinationStop::ProfileChanged);
    }
    None
}

impl LaunchProgress {
    pub(super) fn check_destination(
        &self,
        app: &AppCoordinator,
        private: bool,
    ) -> Result<(), ControlError> {
        let Some(id) = &self.window else {
            return Ok(());
        };
        let state = app.store().snapshot();
        let current = state.window(id.as_str()).map(|w| (w.kind, &w.profile_id));
        match destination_stop(private, self.profile.as_ref(), current) {
            None => Ok(()),
            Some(DestinationStop::WindowClosed) => {
                Err(ControlError::new("no_window", "The launch window closed."))
            }
            Some(DestinationStop::ProfileChanged) => {
                Err(ControlError::new(PROFILE_CHANGED, NewTab::PROFILE_MOVED))
            }
        }
    }
}

impl Destination {
    fn stopped(&self, error: ControlError, accepted: Vec<usize>) -> Result<Value, ControlError> {
        let reason = match error.code {
            PROFILE_CHANGED => PROFILE_CHANGED,
            "no_window" if self.progress.window.is_some() => WINDOW_CLOSED,
            _ => return Err(error),
        };
        Ok(json!({"accepted": accepted, "stopped": reason}))
    }

    async fn deliver(
        mut self,
        app: &AppCoordinator,
        connection: u64,
        urls: Vec<String>,
        more: bool,
    ) -> Result<Value, ControlError> {
        let mut accepted = Vec::new();
        if app.is_shutting_down() {
            return Err(ControlError::new("failed", QUITTING));
        }
        app.control_admits(connection, OPEN_WINDOW)?;
        if let Err(error) = self.progress.check_destination(app, self.private) {
            return self.stopped(error, accepted);
        }
        let state = app.store().snapshot();
        let profile = self
            .progress
            .profile
            .clone()
            .unwrap_or_else(|| state.last_active_profile());
        let search = state.default_search_engine(&profile).url;
        if urls.is_empty() {
            if self.private {
                self.progress
                    .open_decided(app, true, None, None, &[WINDOWS_OPENED])?;
            } else {
                app.open_launch_home()?;
            }
        }
        for (index, input) in urls.into_iter().enumerate() {
            let Some(url) = launch_window_target(&input, &search) else {
                continue;
            };
            let before = self.progress.links;
            if let Err(error) = self
                .progress
                .decide_link(
                    &app.weak(),
                    self.private,
                    url,
                    &[WINDOWS_OPENED],
                    connection,
                )
                .await
            {
                return self.stopped(error, accepted);
            }
            if self.progress.links > before {
                accepted.push(index);
            }
        }
        let mut reply = json!({"accepted": accepted});
        if more {
            let key = uuid::Uuid::new_v4().to_string();
            reply["continuation"] = json!(key);
            let _write = crate::request_ticket::admit_write()?;
            CONTINUATIONS.with(|entries| entries.insert(connection, (key, self)));
            if !app.control_connection_live(connection) {
                forget(connection);
            }
        }
        Ok(reply)
    }
}
