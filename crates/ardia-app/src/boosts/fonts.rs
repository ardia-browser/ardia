use std::collections::HashMap;
use std::sync::Arc;

use ardia_state::DataDir;
use ardia_state::boosts::{FontFace, FontFaces, is_google_family};
use parking_lot::Mutex;

use super::font_download;
use crate::coordinator::AppCoordinator;

enum Font {
    Fetching,
    Ready(Vec<FontFace>),
    Failed,
}

#[derive(Clone, Default)]
pub struct GoogleFonts {
    states: Arc<Mutex<HashMap<String, Font>>>,
}

impl FontFaces for GoogleFonts {
    fn cached(&self, family: &str) -> Vec<FontFace> {
        match self.states.lock().get(family) {
            Some(Font::Ready(faces)) => faces.clone(),
            _ => Vec::new(),
        }
    }
}

impl GoogleFonts {
    fn missing<'a>(&self, families: impl Iterator<Item = &'a str>) -> Vec<String> {
        let mut states = self.states.lock();
        let mut missing = Vec::new();
        for family in families.filter(|family| is_google_family(family)) {
            if !states.contains_key(family) {
                states.insert(family.to_owned(), Font::Fetching);
                missing.push(family.to_owned());
            }
        }
        missing
    }

    fn settle(&self, family: &str, faces: Vec<FontFace>) {
        let state = if faces.is_empty() {
            Font::Failed
        } else {
            Font::Ready(faces)
        };
        self.states.lock().insert(family.to_owned(), state);
    }
}

fn faces_for_first_use(dir: Option<&DataDir>, family: &str) -> Vec<FontFace> {
    if let Some(dir) = dir {
        let kept = font_download::load_saved(dir, family);
        if !kept.is_empty() {
            return kept;
        }
    }
    let Some(transport) = crate::net::shared() else {
        log::warn!("[boosts] no HTTP client to download a Google font");
        return Vec::new();
    };
    match font_download::download(transport.as_ref(), family) {
        Ok(faces) => {
            if let Some(dir) = dir {
                font_download::save(dir, family, &faces);
            }
            faces
        }
        Err(problem) => {
            log::warn!("[boosts] couldn't download a Google font: {problem}");
            Vec::new()
        }
    }
}

impl AppCoordinator {
    pub(crate) fn google_fonts(&self) -> GoogleFonts {
        self.bridge.lock().boost_pushes.fonts()
    }

    pub(crate) fn fetch_missing_boost_fonts<'a>(&self, families: impl Iterator<Item = &'a str>) {
        let fonts = self.google_fonts();
        for family in fonts.missing(families) {
            self.fetch_boost_font(family, &fonts);
        }
    }

    fn fetch_boost_font(&self, family: String, fonts: &GoogleFonts) {
        let dir = self.config.data_dir.clone().map(DataDir::new);
        let me = self.weak();
        let token = crate::counted::token();
        let posted = token.clone();
        let named = family.clone();
        let started = crate::counted::thread_under("boost-font", token, move || {
            let faces = faces_for_first_use(dir.as_ref(), &named);
            if let Some(me) = me.upgrade() {
                me.post_under(posted, move |me| me.boost_font_arrived(&named, faces));
            }
        });
        if let Err(problem) = started {
            log::warn!("[boosts] couldn't start a font download: {problem}");
            fonts.settle(&family, Vec::new());
        }
    }

    fn boost_font_arrived(&self, family: &str, faces: Vec<FontFace>) {
        let arrived = !faces.is_empty();
        self.google_fonts().settle(family, faces);
        if !arrived {
            return;
        }
        self.bridge.lock().boost_pushes.forget_current();
        if let Some(engine) = self.engine() {
            self.apply_boosts(&self.store().snapshot(), &engine);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face() -> FontFace {
        FontFace {
            weight: "400".into(),
            data: "d09GMgAB".into(),
        }
    }

    #[test]
    fn each_google_family_is_wanted_once_and_built_ins_never() {
        let fonts = GoogleFonts::default();
        let wanted = fonts.missing(["Inter", "Charter", "Inter", "Lora", "a;}b"].into_iter());
        assert_eq!(wanted, vec!["Inter".to_owned(), "Lora".to_owned()]);
        assert!(fonts.missing(["Inter", "Lora"].into_iter()).is_empty());
    }

    #[test]
    fn a_font_is_used_only_once_it_arrived_and_a_failure_is_not_retried() {
        let fonts = GoogleFonts::default();
        fonts.missing(["Inter", "Lora"].into_iter());
        assert!(fonts.cached("Inter").is_empty());
        fonts.settle("Inter", vec![face()]);
        fonts.settle("Lora", Vec::new());
        assert_eq!(fonts.cached("Inter"), vec![face()]);
        assert!(fonts.cached("Lora").is_empty());
        assert!(fonts.missing(["Lora"].into_iter()).is_empty());
    }
}
