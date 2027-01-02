use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

use omnibox::safety::is_text_reordering;

use super::{MAX_INDEXED_TEXT_BYTES, MAX_KEYS_PER_DOC, PREFIX_MAX_CHARS, PREFIX_MIN_CHARS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Script {
    Gap,
    Word,
    Unspaced,
    Symbol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IndexKey<'a> {
    kind: u8,
    text: &'a str,
}

impl<'a> IndexKey<'a> {
    const WHOLE: u8 = b'w';
    const PREFIX: u8 = b'p';
    const PAIR: u8 = b'g';

    #[must_use]
    pub const fn kind(&self) -> u8 {
        self.kind
    }

    #[must_use]
    pub const fn text(&self) -> &'a str {
        self.text
    }

    pub(super) const fn is_pair(&self) -> bool {
        self.kind == Self::PAIR
    }
}

const fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}')
}

fn script_of(c: char) -> Script {
    if c.is_ascii() {
        return if c.is_ascii_alphanumeric() {
            Script::Word
        } else {
            Script::Gap
        };
    }
    match c {
        '\u{0e00}'..='\u{0eff}'
        | '\u{1000}'..='\u{109f}'
        | '\u{1780}'..='\u{17ff}'
        | '\u{3040}'..='\u{30ff}'
        | '\u{31f0}'..='\u{31ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9d}'
        | '\u{20000}'..='\u{3ffff}'
            if c.is_alphanumeric() =>
        {
            Script::Unspaced
        }
        '\u{2600}'..='\u{27bf}' | '\u{1f300}'..='\u{1faff}' => Script::Symbol,
        _ if c.is_alphanumeric() => Script::Word,
        _ => Script::Gap,
    }
}

fn fold_char(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().map(|c| if c == 'ς' { 'σ' } else { c })
}

fn push_folded(out: &mut String, text: &str) {
    let mut rest = text;
    while !rest.is_empty() {
        let plain = rest
            .bytes()
            .position(|b| !b.is_ascii())
            .unwrap_or(rest.len());
        let (ascii, tail) = rest.split_at(plain);
        let start = out.len();
        out.push_str(ascii);
        if let Some(added) = out.get_mut(start..) {
            added.make_ascii_lowercase();
        }
        let mut chars = tail.chars();
        if let Some(c) = chars.next() {
            out.extend(fold_char(c));
        }
        rest = chars.as_str();
    }
}

#[must_use]
pub(super) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_folded(&mut out, text);
    out
}

pub(super) fn runs(folded: &str) -> impl Iterator<Item = (Script, &str)> {
    let mut rest = folded;
    std::iter::from_fn(move || {
        loop {
            let first = rest.chars().next()?;
            let script = script_of(first);
            let end = if script == Script::Symbol {
                first.len_utf8()
            } else {
                rest.char_indices()
                    .find(|(_, c)| {
                        script_of(*c) != script && !(script != Script::Gap && is_mark(*c))
                    })
                    .map_or(rest.len(), |(at, _)| at)
            };
            let (run, tail) = rest.split_at(end);
            rest = tail;
            if script != Script::Gap {
                return Some((script, run));
            }
        }
    })
}

pub(super) fn keys_for_run<'a>(script: Script, run: &'a str, mut emit: impl FnMut(IndexKey<'a>)) {
    let mut whole = |text| {
        emit(IndexKey {
            kind: IndexKey::WHOLE,
            text,
        });
    };
    match script {
        Script::Gap => {}
        Script::Symbol => whole(run),
        Script::Word => {
            let ends = run
                .char_indices()
                .skip(1)
                .map(|(at, _)| at)
                .chain(std::iter::once(run.len()));
            let mut reached = 0;
            for (chars, end) in ends.enumerate().take(PREFIX_MAX_CHARS) {
                reached = chars + 1;
                if reached >= PREFIX_MIN_CHARS
                    && let Some(text) = run.get(..end)
                {
                    emit(IndexKey {
                        kind: IndexKey::PREFIX,
                        text,
                    });
                }
            }
            if reached < PREFIX_MIN_CHARS {
                emit(IndexKey {
                    kind: IndexKey::WHOLE,
                    text: run,
                });
            }
        }
        Script::Unspaced => {
            let mut before: Option<usize> = None;
            for (at, c) in run.char_indices() {
                let end = at + c.len_utf8();
                if let Some(text) = run.get(at..end) {
                    emit(IndexKey {
                        kind: IndexKey::WHOLE,
                        text,
                    });
                }
                if let Some(text) = before.and_then(|start| run.get(start..end)) {
                    emit(IndexKey {
                        kind: IndexKey::PAIR,
                        text,
                    });
                }
                before = Some(at);
            }
        }
    }
}

pub fn with_index_keys<R>(
    title: &str,
    body: &str,
    use_keys: impl FnOnce(&HashSet<IndexKey<'_>>) -> R,
) -> R {
    let mut folded = String::with_capacity(title.len() + body.len() + 1);
    push_folded(&mut folded, title);
    folded.push('\n');
    push_folded(&mut folded, body);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut keys: HashSet<IndexKey<'_>> = HashSet::new();
    for (script, run) in runs(&folded) {
        if keys.len() >= MAX_KEYS_PER_DOC {
            break;
        }
        if seen.insert(run) {
            keys_for_run(script, run, |key| {
                if keys.len() < MAX_KEYS_PER_DOC {
                    keys.insert(key);
                }
            });
        }
    }
    use_keys(&keys)
}

fn starts_a_word(text: &str, at: usize) -> bool {
    text.get(..at)
        .and_then(|before| before.chars().next_back())
        .is_none_or(|c| script_of(c) != Script::Word && !is_mark(c))
}

const COMMON_FIRST: &[u8] = b"etaoinshrdlucmfwgypbvkxjqz";

fn rarest(term: &[u8]) -> Option<(usize, u8)> {
    term.iter().copied().enumerate().max_by_key(|(_, byte)| {
        COMMON_FIRST
            .iter()
            .position(|common| common == byte)
            .unwrap_or(COMMON_FIRST.len() / 2)
    })
}

fn find_plain(text: &str, term: &str) -> Option<usize> {
    let (haystack, needle) = (text.as_bytes(), term.as_bytes());
    let (offset, rare) = rarest(needle)?;
    memchr::memchr2_iter(rare, rare.to_ascii_uppercase(), haystack)
        .filter_map(|at| at.checked_sub(offset))
        .find(|&at| {
            text.is_char_boundary(at)
                && starts_a_word(text, at)
                && haystack
                    .get(at..at + needle.len())
                    .is_some_and(|found| found.eq_ignore_ascii_case(needle))
        })
}

fn has_letters_that_fold_to_ascii(text: &str) -> bool {
    !text.is_ascii()
        && ["\u{212a}", "\u{130}"]
            .iter()
            .any(|letter| memchr::memmem::find(text.as_bytes(), letter.as_bytes()).is_some())
}

fn folds_like(text: &str, term: &str) -> Option<usize> {
    let mut wanted = term.chars();
    for (at, c) in text.char_indices() {
        if wanted.as_str().is_empty() {
            return Some(at);
        }
        for folded in fold_char(c) {
            match wanted.next() {
                Some(next) if next == folded => {}
                Some(_) => return None,
                None => return Some(at + c.len_utf8()),
            }
        }
    }
    wanted.as_str().is_empty().then_some(text.len())
}

#[must_use]
pub fn find_folded(text: &str, term: &str) -> Option<Range<usize>> {
    let first = term.chars().next()?;
    let script = script_of(first);
    if script != Script::Word {
        return text.find(term).map(|at| at..at + term.len());
    }
    if term.is_ascii() {
        if let Some(at) = find_plain(text, term) {
            return Some(at..at + term.len());
        }
        if !has_letters_that_fold_to_ascii(text) {
            return None;
        }
    }
    text.char_indices()
        .filter(|(_, c)| fold_char(*c).next() == Some(first))
        .find_map(|(at, _)| {
            if !starts_a_word(text, at) {
                return None;
            }
            folds_like(text.get(at..)?, term).map(|len| at..at + len)
        })
}

#[must_use]
pub fn text_matches_terms(title: &str, body: &str, terms: &[String]) -> bool {
    terms
        .iter()
        .all(|term| find_folded(body, term).is_some() || find_folded(title, term).is_some())
}

fn is_unwanted(c: char) -> bool {
    c.is_control() || is_text_reordering(c)
}

fn is_clean(text: &str) -> bool {
    if text.len() > MAX_INDEXED_TEXT_BYTES || text.starts_with(' ') || text.ends_with(' ') {
        return false;
    }
    let mut previous = b'x';
    for byte in text.bytes() {
        if byte < b' ' || byte == 0x7f || (byte == b' ' && previous == b' ') {
            return false;
        }
        previous = byte;
    }
    text.is_ascii()
        || !text
            .chars()
            .any(|c| !c.is_ascii() && (c.is_whitespace() || is_unwanted(c)))
}

#[must_use]
pub fn clamp_indexed_text(text: &str) -> Cow<'_, str> {
    if is_clean(text) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len().min(MAX_INDEXED_TEXT_BYTES));
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = !out.is_empty();
            continue;
        }
        if is_unwanted(c) {
            continue;
        }
        if out.len() + usize::from(gap) + c.len_utf8() > MAX_INDEXED_TEXT_BYTES {
            break;
        }
        if gap {
            out.push(' ');
            gap = false;
        }
        out.push(c);
    }
    Cow::Owned(out)
}
