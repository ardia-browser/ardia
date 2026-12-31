use browsing::icon_face as shared;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum IconFace {
    Symbol { name: String },
    Emoji { text: String },
}

#[uniffi::export]
#[must_use]
#[allow(clippy::needless_pass_by_value)]
pub fn icon_face(raw: String) -> Option<IconFace> {
    shared::icon_face(&raw).map(|face| match face {
        shared::IconFace::Symbol(name) => IconFace::Symbol { name },
        shared::IconFace::Emoji(text) => IconFace::Emoji { text },
    })
}

#[derive(uniffi::Record)]
pub struct SpaceIconChoice {
    pub icon: String,
    pub title: String,
}

#[uniffi::export]
#[must_use]
pub fn space_icon_choices(query: String) -> Vec<SpaceIconChoice> {
    use browsing::emoji::{matches_terms, search_emoji, search_terms};
    let terms = search_terms(&query);
    browsing::profile_symbols::PROFILE_SYMBOLS
        .iter()
        .filter(|s| matches_terms(&format!("{} {}", s.name, s.title), &terms))
        .map(|s| SpaceIconChoice {
            icon: format!("symbol:{}", s.name),
            title: s.title.into(),
        })
        .chain(search_emoji(&terms).into_iter().map(|e| SpaceIconChoice {
            icon: e.emoji.into(),
            title: e.name.into(),
        }))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn space_icon_choices_share_the_desktop_catalog_and_search() {
        let choices = super::space_icon_choices(String::new());
        assert_eq!(choices.len(), 1870 + 45);
        for (term, icon) in [
            ("cafe", "symbol:cup.and.saucer.fill"),
            ("rocket", "🚀"),
            ("pet", "🐈"),
        ] {
            assert!(
                super::space_icon_choices(term.into())
                    .iter()
                    .any(|item| item.icon == icon)
            );
        }
        assert!(super::space_icon_choices("zzqqxx".into()).is_empty());
    }
}
