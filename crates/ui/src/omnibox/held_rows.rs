use gpui::SharedString;
use state::omnibox::suggest::Suggestion;

pub(super) fn row_identity(row: &Suggestion) -> String {
    match row {
        Suggestion::Page {
            tab_id: Some(tab), ..
        } => format!("tab:{}", tab.as_str()),
        Suggestion::Provider {
            provider_id, url, ..
        } => format!("provider:{provider_id}:{url}"),
        _ => row.key(),
    }
}

pub fn row_id(part: &str, row: &Suggestion) -> SharedString {
    SharedString::from(format!("{part}:{}", row_identity(row)))
}

pub fn same_rows(a: &[Suggestion], b: &[Suggestion]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.key() == y.key())
}

pub fn suggestion_id(row: &Suggestion, fading: Option<usize>) -> SharedString {
    match fading {
        None => row_id("suggestion", row),
        Some(at) => row_id(&format!("suggestion-out-{at}"), row),
    }
}

pub fn rows_wait(
    holding: bool,
    shown_key: Option<&str>,
    shown: &[Suggestion],
    key: &str,
    next: &[Suggestion],
) -> bool {
    holding && shown_key == Some(key) && !shown.is_empty() && !same_rows(shown, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_drawn_both_live_and_fading_has_separate_ids() {
        let row = Suggestion::Page {
            url: "https://one.example/".into(),
            title: "One".into(),
            favicon: None,
            tab_id: None,
            bookmarked: false,
            visited: true,
        };
        let ids = [None, Some(0), Some(3)].map(|fading| suggestion_id(&row, fading));
        assert_ne!(ids[0], ids[1]);
        assert_ne!(ids[1], ids[2]);
        assert_ne!(ids[0], ids[2]);
    }

    #[test]
    fn keyword_results_on_two_parts_of_a_page_have_separate_ids() {
        use state::omnibox::providers::{ProviderRow, ProviderSection, provider_scope_rows};
        let sections = [ProviderSection {
            id: "docs".into(),
            title: "Docs".into(),
            rows: vec![ProviderRow {
                title: "Setup".into(),
                url: "https://docs.example/plan#setup".into(),
                subtitle: None,
                icon: None,
            }],
        }];
        let template = Some("https://docs.example/{query}");
        let rows = provider_scope_rows("plan", "docs", "Docs", template, &sections, 8);
        assert_eq!(rows.len(), 2);
        assert_ne!(
            row_id("suggestion", &rows[0]),
            row_id("suggestion", &rows[1])
        );
    }
}
