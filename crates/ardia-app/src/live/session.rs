use std::sync::Weak;
use std::time::{Duration, Instant};

use ardia_engine::{EngineTabId, OpenTab, Rect, TabCommand, WindowCommand};
use ardia_state::ProfileId;
use serde_json::Value;

use crate::content_blocker::delay;
use crate::coordinator::AppCoordinator;
use crate::hidden_windows::Purpose;

pub type SessionDone = Box<dyn FnOnce(Result<Value, String>) + Send>;
pub type SessionReader = std::sync::Arc<dyn Fn(String, String, String, SessionDone) + Send + Sync>;

pub const LOAD_LIMIT: Duration = Duration::from_secs(20);
pub const READ_LIMIT: Duration = Duration::from_secs(20);
const LOAD_POLL: Duration = Duration::from_millis(50);
const WINDOW_WIDTH: f64 = 1280.0;
const WINDOW_HEIGHT: f64 = 800.0;

fn upgrade(me: &Weak<AppCoordinator>) -> Result<std::sync::Arc<AppCoordinator>, String> {
    me.upgrade().ok_or_else(|| "Ardia is closing".to_owned())
}

async fn loaded(me: &Weak<AppCoordinator>, tab: EngineTabId, origin: &str) -> Result<(), String> {
    let started = Instant::now();
    loop {
        {
            let coordinator = upgrade(me)?;
            let engine = coordinator.engine().ok_or("The engine isn't running")?;
            let info = engine
                .tab_info(tab)
                .map_err(|_| "The page closed before it loaded".to_owned())?;
            if info.closed {
                return Err("The page closed before it loaded".to_owned());
            }
            if !info.loading && info.url.starts_with(origin) {
                return Ok(());
            }
        }
        if started.elapsed() > LOAD_LIMIT {
            return Err("The page didn't load".to_owned());
        }
        let _ = delay(LOAD_POLL).await;
    }
}

impl AppCoordinator {
    pub(crate) fn read_session_page(
        &self,
        profile: ProfileId,
        url: String,
        script: String,
        done: SessionDone,
    ) {
        let me = self.weak();
        self.spawn(async move {
            done(read_in_hidden_tab(&me, &profile, &url, &script).await);
        });
    }

    fn session_window(
        &self,
        profile: ardia_engine::EngineProfileId,
    ) -> Result<crate::hidden_windows::HiddenReservation, String> {
        let engine = self.engine().ok_or("The engine isn't running")?;
        self.reserve_hidden(
            profile,
            Purpose::LiveSession,
            || {
                engine
                    .create_window(Rect::new(0.0, 0.0, WINDOW_WIDTH, WINDOW_HEIGHT))
                    .ok()
            },
            |window| {
                engine
                    .window_command(window, WindowCommand::SetInternal { on: true })
                    .is_ok()
            },
        )
        .ok_or_else(|| "No hidden window was available".to_owned())
    }

    fn close_session_tab(&self, tab: EngineTabId) {
        if !self.may_close_hidden() {
            return;
        }
        if let Some(engine) = self.engine() {
            let _ = engine.tab_command(tab, TabCommand::CloseNow);
        }
    }
}

async fn read_in_hidden_tab(
    me: &Weak<AppCoordinator>,
    profile: &ProfileId,
    url: &str,
    script: &str,
) -> Result<Value, String> {
    let origin = url
        .split_once("://")
        .and_then(|(scheme, rest)| Some(format!("{scheme}://{}", rest.split('/').next()?)))
        .ok_or("The page address is malformed")?;
    let (reservation, tab) = {
        let coordinator = upgrade(me)?;
        let engine_profile = coordinator
            .resolve_profile(profile)
            .ok_or("This profile isn't available")?;
        let reservation = coordinator.session_window(engine_profile)?;
        let engine = coordinator.engine().ok_or("The engine isn't running")?;
        let tab = engine
            .open_tab(
                reservation.window,
                OpenTab {
                    url: url.to_owned(),
                    profile: engine_profile,
                    foreground: true,
                },
            )
            .map_err(|problem| problem.to_string())?;
        coordinator.hidden_tab_added(reservation.window, tab);
        (reservation, tab)
    };
    let outcome = match loaded(me, tab, &origin).await {
        Ok(()) => {
            let reply = {
                let coordinator = upgrade(me)?;
                coordinator.evaluate_engine_tab(tab, script, Some(READ_LIMIT))
            };
            reply
                .await
                .ok_or_else(|| "The page didn't answer".to_owned())
        }
        Err(problem) => Err(problem),
    };
    if let Some(coordinator) = me.upgrade() {
        coordinator.close_session_tab(tab);
    }
    drop(reservation);
    outcome
}
