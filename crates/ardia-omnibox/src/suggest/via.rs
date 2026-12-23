use super::Suggestion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionVia {
    Literal,
    RenamedTab,
    EngineSite,
    SearchFirstInline,
    SpacedAddress,
    OpenTab,
    LeadingTab,
    MatchingTab,
    PathSegment,
    LearnedPick,
}

impl SuggestionVia {
    pub fn as_str(self) -> &'static str {
        match self {
            SuggestionVia::Literal => "literal",
            SuggestionVia::RenamedTab => "renamed_tab",
            SuggestionVia::EngineSite => "engine_site",
            SuggestionVia::SearchFirstInline => "search_first_inline",
            SuggestionVia::SpacedAddress => "spaced_address",
            SuggestionVia::OpenTab => "open_tab",
            SuggestionVia::LeadingTab => "leading_tab",
            SuggestionVia::MatchingTab => "matching_tab",
            SuggestionVia::PathSegment => "path_segment",
            SuggestionVia::LearnedPick => "learned_pick",
        }
    }
}

pub(super) fn shown_via(
    items: &[Suggestion],
    tagged: &[(Suggestion, SuggestionVia)],
) -> Vec<(String, SuggestionVia)> {
    let mut shown: Vec<(String, SuggestionVia)> = Vec::new();
    for item in items {
        if let Some((_, via)) = tagged.iter().rev().find(|(s, _)| s == item) {
            let key = item.key();
            if !shown.iter().any(|(at, _)| *at == key) {
                shown.push((key, *via));
            }
        }
    }
    shown
}
