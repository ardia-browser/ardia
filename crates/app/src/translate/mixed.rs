use std::collections::HashMap;

use serde_json::json;

use super::{LanguageStatus, PageBatch, PageDrain, PageOp, base_language};

const MAX_DOWNLOADS: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Readiness {
    Ready,
    Downloading,
    Unavailable,
}

#[derive(Default)]
pub(super) struct Languages {
    known: HashMap<String, Readiness>,
    pub(super) asked: Vec<String>,
    pub(super) waiting: Vec<String>,
}

impl Languages {
    pub(super) fn downloading(&self) -> Vec<String> {
        let found = self.known.iter();
        let found = found.filter(|(_, ready)| **ready == Readiness::Downloading);
        let unseen = self.waiting.iter();
        let unseen = unseen.filter(|language| !self.known.contains_key(*language));
        found
            .map(|(language, _)| language)
            .chain(unseen)
            .cloned()
            .collect()
    }

    fn may_download(&mut self, language: &str) -> bool {
        if self.asked.iter().any(|asked| asked == language) {
            return true;
        }
        let allowed = self.asked.len() < MAX_DOWNLOADS;
        if allowed {
            self.asked.push(language.to_owned());
        }
        allowed
    }
}

impl PageDrain {
    async fn readiness(&self, source: &str) -> Option<Readiness> {
        let app = self.app.upgrade()?;
        let model = app.translator();
        let live = || app.translate_holds(&self.tab, &self.token);
        Some(match model.status(source, &self.target).await {
            Ok(LanguageStatus::Installed) => Readiness::Ready,
            Ok(LanguageStatus::Supported)
                if self.screen && live() && self.languages.borrow_mut().may_download(source) =>
            {
                if model.prepare(source, &self.target).await.is_err() {
                    Readiness::Unavailable
                } else if model.ready(source, &self.target).await == Ok(true) {
                    Readiness::Ready
                } else {
                    Readiness::Downloading
                }
            }
            _ => Readiness::Unavailable,
        })
    }

    pub(super) async fn select_foreign_passages(&self, batch: &mut PageBatch) -> Option<()> {
        let app = self.app.upgrade()?;
        let live = || app.translate_holds(&self.tab, &self.token);
        let model = app.translator();
        let target = base_language(&self.target);
        let mut skipped = Vec::new();
        for passage in &mut batch.passages {
            if !live() {
                return None;
            }
            let text: String = passage
                .pieces
                .iter()
                .map(|(_, text)| text.as_str())
                .collect();
            if let Some(source) = model.detect(&text).filter(|s| base_language(s) != target) {
                let cached = self.languages.borrow().known.get(&source).copied();
                let ready = match cached {
                    Some(ready) => ready,
                    None => {
                        let ready = self.readiness(&source).await?;
                        let known = &mut self.languages.borrow_mut().known;
                        known.insert(source.clone(), ready);
                        ready
                    }
                };
                if ready == Readiness::Ready {
                    passage.language = Some(source);
                    continue;
                }
            }
            skipped.extend(passage.pieces.iter().map(|(id, _)| *id));
        }
        batch.passages.retain(|passage| passage.language.is_some());
        batch.all_skipped = batch.passages.is_empty() && !skipped.is_empty();
        if !skipped.is_empty() && live() {
            let skip = [json!(self.token), json!([]), json!(skipped)];
            let _ = app.page_call(&self.tab, PageOp::Apply, &skip).await;
        }
        live().then_some(())
    }
}
