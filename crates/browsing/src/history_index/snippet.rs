use super::text::find_folded;

const SMALLEST_WINDOW: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetPart {
    pub text: String,
    pub matched: bool,
}

fn back(text: &str, from: usize, chars: usize) -> usize {
    text.get(..from)
        .and_then(|before| before.char_indices().rev().take(chars).last())
        .map_or(from, |(at, _)| at)
}

fn forward(text: &str, from: usize, chars: usize) -> usize {
    text.get(from..)
        .and_then(|after| after.char_indices().nth(chars))
        .map_or(text.len(), |(at, _)| from + at)
}

#[must_use]
pub fn extract_snippet(text: &str, terms: &[String], max_chars: usize) -> Vec<SnippetPart> {
    let limit = max_chars.max(SMALLEST_WINDOW);
    let clean = text.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    let center = terms
        .iter()
        .filter_map(|term| find_folded(clean, term))
        .map(|found| found.start)
        .min()
        .unwrap_or(0);
    let mut start = back(clean, center, limit / 3);
    let end = forward(clean, start, limit);
    if end == clean.len() {
        start = back(clean, end, limit);
    }
    let window = clean.get(start..end).unwrap_or_default();
    let mut parts = highlight(window, terms);
    if start > 0 {
        edge(&mut parts, "…", true);
    }
    if end < clean.len() {
        edge(&mut parts, "…", false);
    }
    parts
}

fn edge(parts: &mut Vec<SnippetPart>, mark: &str, front: bool) {
    let at = if front { 0 } else { parts.len() };
    let neighbour = if front {
        parts.first_mut()
    } else {
        parts.last_mut()
    };
    match neighbour.filter(|part| !part.matched) {
        Some(part) if front => part.text.insert_str(0, mark),
        Some(part) => part.text.push_str(mark),
        None => parts.insert(
            at,
            SnippetPart {
                text: mark.to_owned(),
                matched: false,
            },
        ),
    }
}

fn highlight(window: &str, terms: &[String]) -> Vec<SnippetPart> {
    let mut parts = Vec::new();
    let mut push = |text: &str, matched: bool| {
        if !text.is_empty() {
            parts.push(SnippetPart {
                text: text.to_owned(),
                matched,
            });
        }
    };
    let mut from = 0;
    while let Some(rest) = window.get(from..).filter(|rest| !rest.is_empty()) {
        let next = terms
            .iter()
            .filter_map(|term| {
                find_after(window, from, term).map(|found| (found.start, usize::MAX - found.end))
            })
            .min();
        let Some((start, reversed_end)) = next else {
            push(rest, false);
            break;
        };
        let end = usize::MAX - reversed_end;
        push(window.get(from..start).unwrap_or_default(), false);
        push(window.get(start..end).unwrap_or_default(), true);
        from = end.max(from + 1);
    }
    parts
}

fn find_after(window: &str, from: usize, term: &str) -> Option<std::ops::Range<usize>> {
    let mut at = from;
    loop {
        let found = find_folded(window.get(at..)?, term)?;
        let (start, end) = (at + found.start, at + found.end);
        if start != at || at == 0 || from == at && !joined(window, at) {
            return Some(start..end);
        }
        at = forward(window, at, 1);
    }
}

fn joined(window: &str, at: usize) -> bool {
    window
        .get(..at)
        .and_then(|before| before.chars().next_back())
        .is_some_and(char::is_alphanumeric)
}
