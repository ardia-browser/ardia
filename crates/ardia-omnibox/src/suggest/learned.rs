use super::{
    Candidate, SuggestOptions, Suggestion, SuggestionIndex, SuggestionResult, SuggestionVia, Tabs,
    page_key, plain_fragment, typed_end,
};
use crate::picks::pick_text;

fn takes_over(first: Option<&Suggestion>, exact: bool) -> bool {
    match first {
        None => false,
        Some(Suggestion::Search { .. }) => true,
        Some(_) => exact,
    }
}

fn rest_of_address(query: &str, page: &Candidate) -> Option<String> {
    if page.shown.clipped || query.contains(char::is_whitespace) {
        return None;
    }
    let at = typed_end(&page.shown.display, &query.to_lowercase())?;
    page.shown.display.get(at..).map(str::to_owned)
}

pub(super) fn lead(
    mut result: SuggestionResult,
    raw: &str,
    index: &SuggestionIndex,
    tabs: &Tabs,
    options: &SuggestOptions<'_>,
) -> SuggestionResult {
    let query = raw.trim();
    let one_word_ended = raw.ends_with(char::is_whitespace) && !query.contains(char::is_whitespace);
    let Some(learned) = options.learned.filter(|learned| {
        options.website_first
            && !options.prevent_inline
            && !one_word_ended
            && options.scope.is_none()
            && takes_over(result.items.first(), learned.exact)
            && options.bangs.and_then(|bangs| bangs.find(query)).is_none()
            && pick_text(query).is_some()
    }) else {
        return result;
    };
    let key = page_key(learned.url);
    let is_learned =
        |row: &Suggestion| matches!(row, Suggestion::Page { url, .. } if page_key(url) == key);
    let section = plain_fragment(learned.url);
    let leads_already = |row: &Suggestion| {
        is_learned(row) && row.url().is_some_and(|url| plain_fragment(url) == section)
    };
    if options.current_url.is_some_and(|url| page_key(url) == key)
        || result.items.first().is_some_and(leads_already)
    {
        return result;
    }
    let page = index
        .by_key
        .get(key.as_str())
        .and_then(|at| index.pages.get(*at))
        .filter(|page| plain_fragment(&page.url) == section);
    let open_tab = options
        .switch_to_open_tab
        .then(|| tabs.open_at(learned.url, false))
        .flatten();
    let Some(row) = open_tab.or_else(|| index.row_at(learned.url).map(|(row, _)| row)) else {
        return result;
    };
    let row_key = row.key();
    result.completion = page
        .and_then(|page| rest_of_address(query, page))
        .unwrap_or_default();
    result.exact_action_yielded = false;
    result.via.retain(|(at, _)| *at != row_key);
    result.via.push((row_key, SuggestionVia::LearnedPick));
    let others = result.items.into_iter().filter(|row| !is_learned(row));
    result.items = std::iter::once(row)
        .chain(others)
        .take(options.limit)
        .collect();
    result
}

#[cfg(test)]
mod tests;
