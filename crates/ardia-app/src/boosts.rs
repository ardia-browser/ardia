mod font_download;
mod fonts;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ardia_engine::{BrowserEngine, EngineProfileId};
use ardia_state::boosts::{Boost, Boosts, compile_with_fonts, engine_json};
use ardia_state::{BrowserState, TabId};

use crate::coordinator::AppCoordinator;

const EMPTY_LIST: &str = "[]";

#[derive(Default)]
pub struct BoostPushes {
    pushed: HashMap<EngineProfileId, (Option<Arc<Boosts>>, String)>,
    fonts: fonts::GoogleFonts,
}

impl BoostPushes {
    fn is_current(&self, engine: EngineProfileId, boosts: &Arc<Boosts>) -> bool {
        self.pushed
            .get(&engine)
            .is_some_and(|(seen, _)| seen.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, boosts)))
    }

    fn json_of(&self, engine: EngineProfileId) -> &str {
        self.pushed
            .get(&engine)
            .map_or(EMPTY_LIST, |(_, json)| json.as_str())
    }

    fn note(&mut self, engine: EngineProfileId, boosts: &Arc<Boosts>, json: String) {
        self.pushed
            .insert(engine, (Some(Arc::clone(boosts)), json));
    }

    fn fonts(&self) -> fonts::GoogleFonts {
        self.fonts.clone()
    }

    fn forget_current(&mut self) {
        for (seen, _) in self.pushed.values_mut() {
            *seen = None;
        }
    }
}

fn fonts_of(boosts: &[Boost]) -> impl Iterator<Item = &str> {
    boosts
        .iter()
        .filter(|boost| boost.enabled)
        .filter_map(|boost| boost.font.as_deref())
}

impl AppCoordinator {
    pub(crate) fn apply_boosts(&self, state: &BrowserState, engine: &Arc<dyn BrowserEngine>) {
        if state.boosts.is_empty() && self.bridge.lock().boost_pushes.pushed.is_empty() {
            return;
        }
        let targets: Vec<_> = {
            let bridge = self.bridge.lock();
            let mut handled = HashSet::new();
            state
                .profiles
                .keys()
                .filter(|profile| !profile.is_incognito())
                .filter_map(|profile| {
                    let engine_profile = bridge.profiles.engine_of(profile)?;
                    handled
                        .insert(engine_profile)
                        .then(|| (profile.clone(), engine_profile))
                })
                .collect()
        };
        let fonts = self.google_fonts();
        for (profile, engine_profile) in targets {
            if self
                .bridge
                .lock()
                .boost_pushes
                .is_current(engine_profile, &state.boosts)
            {
                continue;
            }
            let boosts = state.boosts_of(&profile);
            self.fetch_missing_boost_fonts(fonts_of(boosts));
            let json = engine_json(boosts, &fonts);
            let unchanged = json == self.bridge.lock().boost_pushes.json_of(engine_profile);
            let kept = if unchanged {
                json
            } else {
                match engine.set_profile_boosts(engine_profile, &json) {
                    Ok(()) => json,
                    Err(problem) => {
                        log::warn!("{engine_profile} couldn't take its boosts: {problem}");
                        String::new()
                    }
                }
            };
            self.bridge
                .lock()
                .boost_pushes
                .note(engine_profile, &state.boosts, kept);
        }
    }

    pub(crate) fn preview_boost_on(&self, tab: &TabId, boost: &Boost) -> bool {
        let (Some(engine_tab), Some(engine)) = (self.engine_tab(tab), self.engine()) else {
            log::debug!("{tab} has no page yet to preview a boost");
            return false;
        };
        self.fetch_missing_boost_fonts(boost.font.as_deref().into_iter());
        let json = compile_with_fonts(boost, &self.google_fonts()).json();
        match engine.preview_boost(engine_tab, &json) {
            Ok(applied) => {
                if applied {
                    ardia_telemetry::counts::count("boost_preview_used");
                }
                applied
            }
            Err(problem) => {
                log::warn!("{tab} couldn't preview a boost: {problem}");
                false
            }
        }
    }

    pub(crate) fn clear_boost_preview_on(&self, tab: &TabId) {
        self.with_engine_tab(tab, "clear a boost preview", |engine, engine_tab| {
            engine.clear_boost_preview(engine_tab)
        });
    }
}
