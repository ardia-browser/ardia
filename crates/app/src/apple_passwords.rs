use std::sync::atomic::{AtomicU64, Ordering};

use engine::EngineTabId;
use serde_json::{Value, json};
use state::{BrowserState, TabId};
use ui::settings::extras::{APPLE_PASSWORDS, stored_choice};

use crate::AppCoordinator;
use crate::platform::coordinator_platform::PASSWORD_PANEL;
use crate::webkit::services;

pub(crate) type PasswordPanel = fn(&AppCoordinator, &TabId, Option<EngineTabId>);

fn enabled(state: &BrowserState, tab: &TabId) -> bool {
    state.tab(tab.as_str()).is_some_and(|page| {
        stored_choice(state, &page.profile_id).as_deref() == Some(APPLE_PASSWORDS)
    })
}

fn accepts(data: &Value, generation: Option<u64>, origin: Option<&str>, url: &str) -> bool {
    generation.is_some()
        && data["generation"].as_u64() == generation
        && matches!(
            data["field"].as_str(),
            Some("username" | "password" | "code")
        )
        && origin.is_some_and(|from| {
            from.starts_with("https://") && services::url_origin(url).as_deref() == Some(from)
        })
}

impl AppCoordinator {
    pub(crate) fn sync_apple_passwords(&self) {
        let state = self.shown_state();
        let profiles: std::collections::HashSet<_> = state
            .profiles
            .keys()
            .filter(|id| stored_choice(&state, id).as_deref() == Some(APPLE_PASSWORDS))
            .collect();
        let changes: Vec<_> = {
            let bridge = self.bridge.lock();
            state
                .tabs
                .values()
                .filter_map(|page| {
                    let profile = &page.profile_id;
                    let on = profiles.contains(profile)
                        || (profile.is_incognito()
                            && profiles.contains(&profile.incognito_original()));
                    let active = bridge.runtime(&page.id).password_generation.is_some();
                    (on != active).then_some((&page.id, on))
                })
                .collect()
        };
        for (tab, on) in changes {
            self.configure_passwords(tab, on);
        }
    }

    pub(crate) fn page_passwords_ready(&self, tab: &TabId) {
        if PASSWORD_PANEL.is_some() {
            self.configure_passwords(tab, enabled(&self.store().snapshot(), tab));
        }
    }

    fn configure_passwords(&self, tab: &TabId, on: bool) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !on
            && self
                .bridge
                .lock()
                .runtime(tab)
                .password_generation
                .is_none()
        {
            return;
        }
        let webkit = self.is_webkit_page(tab);
        let live = self.engine_tab(tab);
        if !webkit && live.is_none() {
            return;
        }
        let generation = on.then(|| NEXT.fetch_add(1, Ordering::Relaxed));
        self.bridge.lock().runtime_mut(tab).password_generation = generation;
        let config = generation.map_or(Value::Null, |generation| {
            json!({
                "login": true, "oneTimeCode": true, "generation": generation
            })
        });
        if webkit {
            let script = if on {
                services::PASSWORDS_SCRIPT.as_str()
            } else {
                ""
            };
            services::run(
                tab,
                None,
                &format!("{script}\nwindow.__ardiaPasswords?.configure({config})"),
                None,
            );
        } else if let (Some(engine), Some(live)) = (self.engine(), live)
            && let Err(error) = engine.call_page(live, "fieldProvider", &config.to_string())
        {
            log::debug!("Couldn't configure Apple Passwords: {error}");
        }
    }

    pub(crate) fn request_apple_passwords(
        &self,
        tab: &TabId,
        live: Option<EngineTabId>,
        origin: Option<&str>,
        data: &Value,
    ) {
        let Some(open) = PASSWORD_PANEL else { return };
        if self.config.background || !enabled(&self.store().snapshot(), tab) {
            return;
        }
        let url = match live {
            Some(page) if !self.is_webkit_page(tab) => self
                .engine()
                .and_then(|engine| engine.tab_info(page).ok())
                .map(|info| info.committed_url),
            None => services::page_url(tab),
            _ => None,
        };
        let generation = self.bridge.lock().runtime(tab).password_generation;
        if url.is_some_and(|url| accepts(data, generation, origin, &url)) {
            open(self, tab, live);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_current_login_field_from_the_exact_secure_origin_can_request_passwords() {
        for origin in [
            None,
            Some("null"),
            Some("http://site.test"),
            Some("https://site.test"),
            Some("https://sub.site.test"),
            Some("https://site.test:8443"),
        ] {
            for generation in [None, Some(41), Some(42)] {
                for field in ["username", "password", "code", "address", ""] {
                    let data = json!({"field":field, "generation":42});
                    assert_eq!(
                        accepts(&data, generation, origin, "https://site.test/login"),
                        origin == Some("https://site.test")
                            && generation == Some(42)
                            && matches!(field, "username" | "password" | "code")
                    );
                    assert!(!accepts(
                        &data,
                        generation,
                        origin,
                        "http://site.test/login"
                    ));
                }
            }
        }
        let url = "https://site.test";
        for bad in [
            Value::Null,
            json!([]),
            json!({"field":"username"}),
            json!({"field":"password","generation":"42"}),
        ] {
            assert!(!accepts(&bad, Some(42), Some(url), url));
        }
    }
}
