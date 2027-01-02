use std::sync::Arc;

use state::TabId;
use ui::site::model::TranslateView;

use super::{
    AppCoordinator, MULTIPLE_LANGUAGES, PAGE_MENU_SHOW_ORIGINAL, PAGE_MENU_TRANSLATE,
    TranslateOrigin, never_translated, translatable_host,
};

impl AppCoordinator {
    pub(crate) fn translation_available(&self) -> bool {
        self.translator().available()
    }

    pub(super) fn mixed_translation(&self, tab: &TabId) -> bool {
        let state = self.store.snapshot();
        state.settings.always_offer_translate
            && state.tab(tab.as_str()).is_some_and(|listed| {
                !translatable_host(&listed.url).is_empty()
                    && !never_translated(&state.settings, &listed.profile_id, &listed.url)
            })
    }

    pub(crate) fn translate_view_for(&self, tab: &TabId) -> TranslateView {
        let translator = self.translator();
        if !translator.available() {
            return TranslateView::default();
        }
        let current = self.translate_state(tab);
        let target = self.default_target();
        let source = current
            .source()
            .or_else(|| self.mixed_translation(tab).then_some(MULTIPLE_LANGUAGES));
        TranslateView {
            available: true,
            source: source.map(str::to_owned),
            translated: !current.is_idle(),
            never: self.tab_never_translated(tab),
            source_name: source
                .map(|source| translator.language_name(source))
                .unwrap_or_default(),
            target_name: translator.language_name(&target),
        }
    }

    pub(crate) fn translate_page_menu_item(&self, tab: &TabId) -> Option<(&'static str, String)> {
        let view = self.translate_view_for(tab);
        if view.translated {
            return Some((PAGE_MENU_SHOW_ORIGINAL, "Show Original".to_owned()));
        }
        view.source?;
        Some((
            PAGE_MENU_TRANSLATE,
            format!("Translate to {}", view.target_name),
        ))
    }

    pub(crate) fn translate_page_menu_command(self: &Arc<Self>, tab: TabId, item: &str) -> bool {
        match item {
            PAGE_MENU_TRANSLATE => self.translate_page_to(tab, None, TranslateOrigin::PageMenu),
            PAGE_MENU_SHOW_ORIGINAL => self.show_original(tab),
            _ => return false,
        }
        true
    }
}
