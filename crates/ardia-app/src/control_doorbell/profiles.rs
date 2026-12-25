use std::sync::atomic::Ordering;

use ardia_state::{BrowserState, ProfileId};
use serde_json::{Value, json};

use super::*;
use crate::control_approvals::{Access, ProfileAccess};
use crate::ipc::ControlError;
use crate::reconcile::canonical_profile_folder;

static NEXT_QUESTION: AtomicU64 = AtomicU64::new(1 << 63);

pub(super) fn refused() -> ControlError {
    ControlError::new(
        "refused",
        "This program needs permission for that profile or operation.",
    )
}

fn target(state: &BrowserState, params: &Value) -> Result<ProfileId, ControlError> {
    let name = params["profile"].as_str().ok_or_else(refused)?;
    crate::control_profiles::control_profile(state, name).map_err(|_| refused())
}

fn web_url(params: &Value) -> Result<String, ControlError> {
    let url = params["url"].as_str().ok_or_else(refused)?;
    let url = crate::control_ops::openable_url(url).map_err(|_| refused())?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(refused());
    }
    Ok(url)
}

fn scoped_row(state: &BrowserState, id: &str) -> Value {
    let mut row = crate::control_tabs::tab_row(state, id);
    row["opener"] = Value::Null;
    row
}

fn deadline(
    rule: Option<&ProfileAccess>,
    once: bool,
    timed: Option<f64>,
    now: f64,
) -> Option<Option<f64>> {
    match rule {
        Some(ProfileAccess::Always) => Some(None),
        Some(ProfileAccess::Ask) if once => Some(None),
        Some(ProfileAccess::Ask) => timed.filter(|end| now < *end).map(Some),
        None => None,
    }
}

impl AppCoordinator {
    pub(crate) fn change_profile_access(
        &self,
        key: &str,
        data: Option<&str>,
        rule: &str,
    ) -> Result<Value, String> {
        let dir = self.config.data_dir.as_deref().ok_or("No data folder")?;
        let gate = self.control_gate();
        let _changing = gate.approvals_changing.lock();
        let saved = crate::control_approvals::set_access(dir, key, data, rule, now_seconds())?;
        let mut revoking = Vec::new();
        let mut state = gate.state.lock();
        if let Some(data) = data {
            state.temporary.remove(&(key.to_owned(), data.to_owned()));
            for (&connection, live) in &mut state.live {
                if live.retired || live.principal() != Some(key) {
                    continue;
                }
                if live.grant.scoped.is_none() || live.endpoint_data.as_deref() == Some(data) {
                    live.retire();
                    if std::mem::take(&mut live.issued_token) {
                        revoking.push(token_grant_for_connection(connection));
                    }
                } else {
                    live.once.remove(data);
                    live.grant.scoped = Some(saved.clone());
                }
            }
        } else {
            state.retire_key(key, &mut revoking);
        }
        drop(state);
        self.revoke_devtools_grants(revoking);
        Ok(Value::Null)
    }

    pub(crate) fn profile_limited(&self, connection: u64) -> bool {
        connection != 0
            && self
                .control_gate()
                .state
                .lock()
                .live
                .get(&connection)
                .is_none_or(|live| live.retired || live.grant.scoped.is_some())
    }

    pub(crate) fn check_profile_method(
        &self,
        connection: u64,
        method: &str,
    ) -> Result<(), ControlError> {
        if self.profile_limited(connection)
            && !matches!(
                method,
                "hello"
                    | "caller"
                    | "methods"
                    | "status"
                    | "profiles.list"
                    | "tabs.list"
                    | "tabs.get"
                    | "tabs.open"
                    | "tabs.navigate"
                    | "tabs.reload"
                    | "tabs.back"
                    | "tabs.forward"
                    | "access.challenge"
                    | "access.identify"
                    | "access.request"
                    | crate::control_methods::DEVTOOLS_ENDPOINT
            )
        {
            return Err(refused());
        }
        Ok(())
    }

    pub(crate) fn profile_reply_permit(
        &self,
        connection: u64,
    ) -> impl Fn() -> bool + Send + Sync + use<> {
        let before = self
            .profile_limited(connection)
            .then(|| self.allowed_data(connection));
        let weak = self.weak();
        move || match &before {
            None => true,
            Some(Err(_)) => false,
            Some(Ok(prior)) => weak.upgrade().is_some_and(|app| {
                app.allowed_data(connection).is_ok_and(|now| {
                    prior.iter().all(|(id, end)| {
                        now.get(id) == Some(end) && end.is_none_or(|time| time > now_seconds())
                    })
                })
            }),
        }
    }

    fn allowed_data(&self, connection: u64) -> Result<BTreeMap<String, Option<f64>>, ControlError> {
        let gate = self.control_gate();
        let state = gate.state.lock();
        let live = state
            .live
            .get(&connection)
            .filter(|l| !l.retired)
            .ok_or_else(refused)?;
        let approval = live.grant.scoped.as_ref().ok_or_else(refused)?;
        if matches!(approval.access, Access::Agents(_)) {
            return Ok(BTreeMap::new());
        }
        let Access::Profiles(rules) = &approval.access else {
            return Err(refused());
        };
        let now = now_seconds();
        if !approval.live(now) {
            return Err(refused());
        }
        Ok(rules
            .iter()
            .filter_map(|(id, rule)| {
                let timed = state
                    .temporary
                    .get(&(approval.key.clone(), id.clone()))
                    .copied();
                let end = deadline(Some(rule), live.once.contains(id), timed, now)?;
                Some((
                    id.clone(),
                    match (end, approval.until) {
                        (Some(a), Some(b)) => Some(a.min(b)),
                        _ => end.or(approval.until),
                    },
                ))
            })
            .collect())
    }

    pub(crate) fn scoped_endpoint(
        &self,
        connection: u64,
        params: &Value,
    ) -> Result<(String, Option<f64>), ControlError> {
        let allowed = self.allowed_data(connection)?;
        let state = self.store().snapshot();
        let id = if params.get("profile").is_some() {
            target(&state, params)?
        } else {
            if allowed.len() != 1 {
                return Err(refused());
            }
            state
                .profiles
                .values()
                .find(|p| {
                    !p.id.is_incognito()
                        && allowed.contains_key(&ardia_state::profiles::chromium_profile_folder(
                            &p.engine_profile(),
                        ))
                })
                .ok_or_else(refused)?
                .id
                .clone()
        };
        let folder = canonical_profile_folder(&state, &id);
        let until = *allowed.get(&folder).ok_or_else(refused)?;
        if folder.contains(['/', '\0', '\\']) {
            return Err(refused());
        }
        let path = match self.service_profile_dir(&id) {
            Some(path)
                if std::path::Path::new(&path).file_name()
                    == Some(std::ffi::OsStr::new(&folder)) =>
            {
                path
            }
            Some(_) => return Err(refused()),
            None => self
                .config
                .data_dir
                .as_ref()
                .ok_or_else(refused)?
                .join(crate::adopt::ENGINE_DIR)
                .join(&folder)
                .to_str()
                .ok_or_else(refused)?
                .to_owned(),
        };
        let mut path = std::path::PathBuf::from(path);
        if !path.is_absolute() {
            return Err(refused());
        }
        path.set_file_name(ardia_engine::desktop::physical_profile_folder(
            self.backend(),
            &folder,
        ));
        let path = path.into_os_string().into_string().map_err(|_| refused())?;
        let data = folder;
        let gate = self.control_gate();
        let mut gate_state = gate.state.lock();
        let live = gate_state
            .live
            .get_mut(&connection)
            .filter(|l| !l.retired)
            .ok_or_else(refused)?;
        if live
            .endpoint_data
            .as_ref()
            .is_some_and(|prior| prior != &data)
        {
            return Err(refused());
        }
        live.endpoint_data = Some(data.clone());
        drop(gate_state);
        if self.allowed_data(connection)?.get(&data) != Some(&until) {
            return Err(refused());
        }
        Ok((path, until))
    }

    pub(crate) fn request_profile_access(
        &self,
        connection: u64,
        params: &Value,
    ) -> Result<Value, ControlError> {
        self.control_admits(connection, "access.request")?;
        let snapshot = self.store().snapshot();
        let id = target(&snapshot, params)?;
        let data = canonical_profile_folder(&snapshot, &id);
        if !self.profile_limited(connection) || self.allowed_data(connection)?.contains_key(&data) {
            return Ok(json!({"allowed":true}));
        }
        let gate = self.control_gate();
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let ask = NEXT_QUESTION.fetch_add(1, Ordering::Relaxed);
        let expires = now_seconds() + ASK_SECONDS;
        let question = {
            let mut state = gate.state.lock();
            let approval = state
                .live
                .get(&connection)
                .and_then(|l| l.grant.scoped.as_ref())
                .ok_or_else(refused)?;
            if !approval.asks_for(&data) || state.profile_questions.len() >= MAX_WAITING {
                return Err(refused());
            }
            let question = Question {
                ask,
                name: approval.name.clone(),
                signed_by: approval.signed_by.clone(),
                path: approval.path.clone().unwrap_or_default(),
                identifier: String::new(),
                remember: false,
                profile: Some(snapshot.profiles[&id].name.clone()),
                deadline: expires,
                asked_under: crate::counted::carried(),
            };
            state.profile_questions.insert(ask, send);
            question
        };
        self.post(move |me| {
            let gate = me.control_gate();
            let mut state = gate.state.lock();
            if !state.profile_questions.contains_key(&ask) {
                return;
            }
            let steps = state.prompts.asked(question, now_seconds());
            drop(state);
            me.run_prompt_steps(steps);
        });
        let started = std::time::Instant::now();
        let answer = loop {
            let remaining = Duration::from_secs_f64(ASK_SECONDS).saturating_sub(started.elapsed());
            if remaining.is_zero()
                || !gate.state.lock().live.get(&connection).is_some_and(|live| {
                    !live.retired
                        && !live.peer.left()
                        && live
                            .grant
                            .scoped
                            .as_ref()
                            .is_some_and(|a| a.live(now_seconds()) && a.asks_for(&data))
                })
            {
                break Err(std::sync::mpsc::RecvTimeoutError::Disconnected);
            }
            match receive.recv_timeout(remaining.min(TICK)) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                answer => break answer,
            }
        };
        gate.state.lock().profile_questions.remove(&ask);
        self.post(move |me| {
            let steps = me.control_gate().state.lock().prompts.ended(ask);
            me.run_prompt_steps(steps);
        });
        self.control_admits(connection, "access.request")?;
        let now = now_seconds();
        let current = self.store().snapshot();
        if now >= expires
            || !current.profiles.contains_key(&id)
            || canonical_profile_folder(&current, &id) != data
        {
            return Err(refused());
        }
        let mut state = gate.state.lock();
        let live = state
            .live
            .get_mut(&connection)
            .filter(|l| !l.retired)
            .ok_or_else(refused)?;
        if live.peer.left() {
            return Err(refused());
        }
        let key = live.principal().ok_or_else(refused)?.to_owned();
        if !live
            .grant
            .scoped
            .as_ref()
            .is_some_and(|a| a.asks_for(&data))
        {
            return Err(refused());
        }
        match answer {
            Ok(Outcome::Once) => {
                live.once.insert(data);
            }
            Ok(Outcome::HalfHour) => {
                state.temporary.insert((key, data), now + HALF_HOUR_SECONDS);
            }
            _ => return Err(refused()),
        }
        Ok(json!({"allowed":true}))
    }

    pub(crate) fn scoped_answer(
        &self,
        connection: u64,
        method: &str,
        params: &Value,
    ) -> Result<Value, ControlError> {
        let state = self.store().snapshot();
        let allowed = if method == "tabs.open" && !self.profile_limited(connection) {
            state
                .profiles
                .values()
                .map(|p| {
                    (
                        ardia_state::profiles::chromium_profile_folder(&p.engine_profile()),
                        None,
                    )
                })
                .collect()
        } else {
            self.allowed_data(connection)?
        };
        let visible = |id: &ProfileId| {
            !id.is_incognito()
                && state.profiles.contains_key(id)
                && allowed.contains_key(&canonical_profile_folder(&state, id))
        };
        match method {
            "profiles.list" => Ok(Value::Array(
                state
                    .profile_order
                    .iter()
                    .filter(|id| visible(id))
                    .map(|id| json!({"id":id,"name":state.profiles[id].name}))
                    .collect(),
            )),
            "tabs.open" => {
                let profile = target(&state, params)?;
                if !visible(&profile) {
                    return Err(refused());
                }
                let window = state
                    .window_order
                    .iter()
                    .find(|id| {
                        crate::control_methods::eligible_kind(&state, id.as_str()) == Some("normal")
                    })
                    .cloned()
                    .ok_or_else(refused)?;
                let url = web_url(params)?;
                let tab = self
                    .dispatch_action(ardia_state::Action::NewTab {
                        window,
                        tab: ardia_state::NewTab {
                            profile: Some(profile.clone()),
                            url: Some(url),
                            background: true,
                            ..Default::default()
                        },
                    })
                    .map_err(|_| refused())?
                    .tab
                    .ok_or_else(refused)?;
                let current = self.store().snapshot();
                if current
                    .tab(tab.as_str())
                    .is_none_or(|t| t.profile_id != profile)
                    || self.profile_limited(connection)
                        && !self
                            .allowed_data(connection)?
                            .contains_key(&canonical_profile_folder(&current, &profile))
                {
                    return Err(refused());
                }
                Ok(json!({"tab":tab}))
            }
            "tabs.list" => {
                let profile = params
                    .get("profile")
                    .map(|_| target(&state, params))
                    .transpose()
                    .ok()
                    .flatten();
                Ok(Value::Array(
                    state
                        .tabs
                        .values()
                        .filter(|t| {
                            visible(&t.profile_id)
                                && crate::control_methods::eligible_tab(&state, t.id.as_str())
                                && (params.get("profile").is_none()
                                    || profile.as_ref() == Some(&t.profile_id))
                                && params
                                    .get("window")
                                    .is_none_or(|w| w.as_str() == Some(t.window_id.as_str()))
                        })
                        .map(|t| scoped_row(&state, t.id.as_str()))
                        .collect(),
                ))
            }
            "tabs.get" | "tabs.navigate" | "tabs.reload" | "tabs.back" | "tabs.forward" => {
                let tab = params["tab"]
                    .as_str()
                    .and_then(|id| state.tab(id))
                    .filter(|t| {
                        visible(&t.profile_id)
                            && crate::control_methods::eligible_tab(&state, t.id.as_str())
                    })
                    .ok_or_else(refused)?;
                if method == "tabs.navigate" {
                    web_url(params)?;
                }
                let reply = self.control_tabs_method(connection, method, params)?;
                let current = self.store().snapshot();
                let after = current.tab(tab.id.as_str()).ok_or_else(refused)?;
                if !self
                    .allowed_data(connection)?
                    .contains_key(&canonical_profile_folder(&current, &after.profile_id))
                {
                    return Err(refused());
                }
                if matches!(method, "tabs.reload" | "tabs.back" | "tabs.forward") {
                    return Ok(reply);
                }
                Ok(scoped_row(&current, after.id.as_str()))
            }
            "status" => {
                Ok(json!({"version":crate::cli::current_app_version(),"profileScoped":true}))
            }
            _ => Err(refused()),
        }
    }
}

#[cfg(test)]
#[path = "profile_tests.rs"]
mod tests;
