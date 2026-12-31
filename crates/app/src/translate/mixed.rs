use serde_json::json;

use super::{LanguageStatus, PageBatch, PageDrain, PageOp, base_language};

impl PageDrain {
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
                let cached = self.languages.borrow().get(&source).copied();
                let ready = if let Some(ready) = cached {
                    ready
                } else {
                    let ready = match model.status(&source, &self.target).await {
                        Ok(LanguageStatus::Installed) => true,
                        Ok(LanguageStatus::Supported) if self.screen && live() => {
                            model.prepare(&source, &self.target).await.is_ok()
                                && live()
                                && model.ready(&source, &self.target).await == Ok(true)
                        }
                        _ => false,
                    };
                    self.languages.borrow_mut().insert(source.clone(), ready);
                    ready
                };
                if ready {
                    passage.language = Some(source);
                    continue;
                }
            }
            skipped.extend(passage.pieces.iter().map(|(id, _)| *id));
        }
        batch.passages.retain(|passage| passage.language.is_some());
        batch.all_skipped = batch.passages.is_empty() && !skipped.is_empty();
        if !live() {
            return None;
        }
        if !skipped.is_empty() {
            let ack = app
                .page_call(
                    &self.tab,
                    PageOp::Apply,
                    &[json!(self.token), json!([]), json!(skipped)],
                )
                .await
                .ok()??;
            if ack.as_bool() != Some(true) {
                return None;
            }
        }
        Some(())
    }
}
