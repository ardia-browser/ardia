use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextFragment {
    pub prefix: Option<String>,
    pub start: String,
    pub end: Option<String>,
    pub suffix: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionContext {
    pub selected: String,
    pub before: String,
    pub after: String,
    pub page_text: String,
}

const MAX_EXACT_WORDS: usize = 10;
const RANGE_WORDS: usize = 3;
const MAX_CONTEXT_WORDS: usize = 5;

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words_of(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn has_multiple_matches(haystack: &str, needle: &str) -> bool {
    let Some(first_char) = needle.chars().next() else {
        return false;
    };
    let Some(first_match) = haystack.find(needle) else {
        return false;
    };
    haystack[first_match + first_char.len_utf8()..].contains(needle)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_end(s: &str) -> &str {
    let start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(s.len(), |(i, _)| i);
    &s[start..]
}

fn word_start(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(s.len(), |(i, _)| i);
    &s[..end]
}

fn to_word_boundaries(context: &SelectionContext) -> SelectionContext {
    let selected = &context.selected;
    let head = if selected.chars().next().is_some_and(is_word) {
        word_end(&context.before)
    } else {
        ""
    };
    let tail = if selected.chars().next_back().is_some_and(is_word) {
        word_start(&context.after)
    } else {
        ""
    };
    SelectionContext {
        selected: format!("{head}{selected}{tail}"),
        before: context.before[..context.before.len() - head.len()].to_owned(),
        after: context.after[tail.len()..].to_owned(),
        page_text: context.page_text.clone(),
    }
}

fn split_blocks(selected: &str) -> Vec<String> {
    selected
        .split('\n')
        .map(normalize)
        .filter(|b| !b.is_empty())
        .collect()
}

fn non_empty(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}

fn exact_fragment(
    start: String,
    before_words: &[String],
    after_words: &[String],
    is_repeated: &impl Fn(&str) -> bool,
) -> TextFragment {
    if !is_repeated(&start) {
        return TextFragment {
            start,
            ..TextFragment::default()
        };
    }
    let mut n = 1;
    loop {
        let prefix = before_words[before_words.len().saturating_sub(n)..].join(" ");
        let suffix = after_words[..n.min(after_words.len())].join(" ");
        let exhausted = n >= MAX_CONTEXT_WORDS || n >= before_words.len().max(after_words.len());
        let joined = [prefix.as_str(), start.as_str(), suffix.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if exhausted || !is_repeated(&joined) {
            return TextFragment {
                prefix: non_empty(prefix),
                start,
                end: None,
                suffix: non_empty(suffix),
            };
        }
        n += 1;
    }
}

fn lower_words(words: &[String]) -> Vec<String> {
    words.iter().map(|w| w.to_lowercase()).collect()
}

fn fallback_context(
    page_text: &str,
    sel_blocks: &[Vec<String>],
    before_words: &[String],
    after_words: &[String],
) -> (Vec<String>, Vec<String>) {
    let need_before = before_words.is_empty();
    let need_after = after_words.is_empty();
    if (!need_before && !need_after) || sel_blocks.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let page_blocks: Vec<Vec<String>> = split_blocks(page_text)
        .into_iter()
        .map(|b| words_of(&b))
        .filter(|b| !b.is_empty())
        .collect();
    let span = sel_blocks.len();
    if page_blocks.len() < span {
        return (Vec::new(), Vec::new());
    }
    let page_lower: Vec<Vec<String>> = page_blocks.iter().map(|b| lower_words(b)).collect();
    let sel_lower: Vec<Vec<String>> = sel_blocks.iter().map(|b| lower_words(b)).collect();
    let before_lower = lower_words(before_words);
    let after_lower = lower_words(after_words);
    let mut found: Option<(usize, usize, usize)> = None;
    for i in 0..=page_lower.len() - span {
        if span == 1 {
            let line = &page_lower[i];
            let needle = &sel_lower[0];
            if line.len() < needle.len() {
                continue;
            }
            for pos in 0..=line.len() - needle.len() {
                if line[pos..pos + needle.len()] != needle[..] {
                    continue;
                }
                if !need_before
                    && (pos < before_lower.len()
                        || line[pos - before_lower.len()..pos] != before_lower[..])
                {
                    continue;
                }
                if !need_after && !line[pos + needle.len()..].starts_with(&after_lower) {
                    continue;
                }
                if found.is_some() {
                    return (Vec::new(), Vec::new());
                }
                found = Some((i, pos, pos + needle.len()));
            }
        } else {
            let first_line = &page_lower[i];
            let first_sel = &sel_lower[0];
            let last_line = &page_lower[i + span - 1];
            let last_sel = &sel_lower[span - 1];
            if !first_line.ends_with(first_sel) {
                continue;
            }
            let start_offset = first_line.len() - first_sel.len();
            if !need_before && !first_line[..start_offset].ends_with(&before_lower) {
                continue;
            }
            if !(1..span - 1).all(|k| page_lower[i + k] == sel_lower[k]) {
                continue;
            }
            if !last_line.starts_with(last_sel) {
                continue;
            }
            if !need_after && !last_line[last_sel.len()..].starts_with(&after_lower) {
                continue;
            }
            if found.is_some() {
                return (Vec::new(), Vec::new());
            }
            found = Some((i, start_offset, last_sel.len()));
        }
    }
    let Some((start_block, start_offset, end_offset)) = found else {
        return (Vec::new(), Vec::new());
    };
    let end_block = start_block + span - 1;
    let before = if need_before {
        if start_offset > 0 {
            page_blocks[start_block][..start_offset].to_vec()
        } else if start_block > 0 {
            page_blocks[start_block - 1].clone()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let after = if need_after {
        if end_offset < page_blocks[end_block].len() {
            page_blocks[end_block][end_offset..].to_vec()
        } else if end_block + 1 < page_blocks.len() {
            page_blocks[end_block + 1].clone()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    (before, after)
}

pub fn choose_text_fragment(context: &SelectionContext) -> Option<TextFragment> {
    let SelectionContext {
        selected,
        before,
        after,
        page_text,
    } = to_word_boundaries(context);
    let blocks = split_blocks(&selected);
    if blocks.is_empty() {
        return None;
    }
    let page = normalize(&page_text).to_lowercase();
    let is_repeated = |text: &str| has_multiple_matches(&page, &text.to_lowercase());
    let sel_blocks: Vec<Vec<String>> = blocks.iter().map(|b| words_of(b)).collect();
    let all: Vec<String> = sel_blocks.iter().flatten().cloned().collect();
    let mut before_words = words_of(&before);
    let mut after_words = words_of(&after);
    if before_words.is_empty() || after_words.is_empty() {
        let (extra_before, extra_after) =
            fallback_context(&page_text, &sel_blocks, &before_words, &after_words);
        if before_words.is_empty() {
            before_words = extra_before;
        }
        if after_words.is_empty() {
            after_words = extra_after;
        }
    }

    if blocks.len() == 1 && all.len() <= MAX_EXACT_WORDS {
        return Some(exact_fragment(
            all.join(" "),
            &before_words,
            &after_words,
            &is_repeated,
        ));
    }
    let first = &sel_blocks[0];
    let last = &sel_blocks[sel_blocks.len() - 1];
    let single_block = sel_blocks.len() == 1;
    let start_limit = if single_block {
        all.len().saturating_sub(1).max(1)
    } else {
        first.len()
    };
    let mut start_n = RANGE_WORDS.min(start_limit);
    while start_n < start_limit && is_repeated(&first[..start_n].join(" ")) {
        start_n += 1;
    }
    let start = first[..start_n].join(" ");
    let mut prefix = None;
    if is_repeated(&start) && !before_words.is_empty() {
        let max_p = MAX_CONTEXT_WORDS.min(before_words.len());
        for p in 1..=max_p {
            let candidate = before_words[before_words.len() - p..].join(" ");
            if p == max_p || !is_repeated(&format!("{candidate} {start}")) {
                prefix = non_empty(candidate);
                break;
            }
        }
    }
    let rest_lower = all[start_n..].join(" ").to_lowercase();
    let end_limit = if single_block {
        all.len().saturating_sub(start_n).max(1)
    } else {
        last.len()
    };
    let matches_only_at_end = |end_str: &str, suffix_str: &str| {
        let end_lower = end_str.to_lowercase();
        let (haystack, needle) = if suffix_str.is_empty() {
            (rest_lower.clone(), end_lower)
        } else {
            let suffix_lower = suffix_str.to_lowercase();
            (
                format!("{rest_lower} {suffix_lower}"),
                format!("{end_lower} {suffix_lower}"),
            )
        };
        haystack.len() >= needle.len()
            && haystack.find(&needle) == Some(haystack.len() - needle.len())
    };
    let mut end_n = RANGE_WORDS.min(end_limit);
    while end_n < end_limit && !matches_only_at_end(&last[last.len() - end_n..].join(" "), "") {
        end_n += 1;
    }
    let end = last[last.len() - end_n..].join(" ");
    let mut suffix = None;
    if !matches_only_at_end(&end, "") && !after_words.is_empty() {
        let max_s = MAX_CONTEXT_WORDS.min(after_words.len());
        for s in 1..=max_s {
            let candidate = after_words[..s].join(" ");
            if s == max_s || matches_only_at_end(&end, &candidate) {
                suffix = non_empty(candidate);
                break;
            }
        }
    }
    if single_block && !matches_only_at_end(&end, suffix.as_deref().unwrap_or("")) {
        return Some(exact_fragment(
            all.join(" "),
            &before_words,
            &after_words,
            &is_repeated,
        ));
    }
    Some(TextFragment {
        prefix,
        start,
        end: non_empty(end),
        suffix,
    })
}

fn encode_term(s: &str) -> String {
    let mut out = String::new();
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn text_directive(fragment: &TextFragment) -> String {
    let parts: Vec<String> = [
        fragment
            .prefix
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(|p| format!("{}-", encode_term(p))),
        Some(encode_term(&fragment.start)).filter(|s| !s.is_empty()),
        fragment
            .end
            .as_deref()
            .filter(|e| !e.is_empty())
            .map(encode_term),
        fragment
            .suffix
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| format!("-{}", encode_term(s))),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("text={}", parts.join(","))
}

pub fn with_text_fragment(url: &str, fragment: &TextFragment) -> String {
    let (base, mut reference) = match url.find('#') {
        Some(hash) => (&url[..hash], &url[hash + 1..]),
        None => (url, ""),
    };
    if let Some(directive) = reference.find(":~:") {
        reference = &reference[..directive];
    }
    format!("{base}#{reference}:~:{}", text_directive(fragment))
}

pub const SELECTION_CONTEXT_SCRIPT: &str = r#"(() => {
  const sel = getSelection();
  if (!sel || sel.isCollapsed || !sel.rangeCount) return post("result", "null");
  const range = sel.getRangeAt(0);
  const block = (node) => {
    let el = node.nodeType === 1 ? node : node.parentElement;
    while (el && el !== document.body && !/^(block|list-item|table|table-cell|flex|grid)$/.test(getComputedStyle(el).display)) el = el.parentElement;
    return el || document.body;
  };
  const text = (from, to) => {
    const r = document.createRange();
    try { r.setStart(...from); r.setEnd(...to); } catch (e) { return ""; }
    return r.toString();
  };
  const startBlock = block(range.startContainer), endBlock = block(range.endContainer);
  post("result", JSON.stringify({
    selected: sel.toString(),
    before: text([startBlock, 0], [range.startContainer, range.startOffset]),
    after: text([range.endContainer, range.endOffset], [endBlock, endBlock.childNodes.length]),
    pageText: (document.body.innerText || "").slice(0, 3000000),
  }));
})()"#;

pub const HAS_SELECTION_SCRIPT: &str =
    "post(\"result\", JSON.stringify(!!String(getSelection() || \"\").trim()))";

pub fn link_to_selection(url: &str, context: &SelectionContext) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http:") || lower.starts_with("https:")) {
        return None;
    }
    let fragment = choose_text_fragment(context)?;
    Some(crate::omnibox::url::clean_url(&with_text_fragment(
        url, &fragment,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn multiple_matches_agree_with_counting_at_character_boundaries(
            haystack in prop_oneof!["[abé中😀]{0,40}", "(?s:.{0,40})"],
            needle in "[abé中😀]{0,5}",
            start in any::<prop::sample::Index>(),
            length in 1..6usize,
        ) {
            let derived: String = haystack
                .chars()
                .skip(start.index(haystack.chars().count() + 1))
                .take(length)
                .collect();
            for (haystack, needle) in [
                (haystack.as_str(), needle.as_str()),
                (haystack.as_str(), derived.as_str()),
                ("😀😀😀", "😀😀"),
                ("abé", "é"),
                ("ab", ""),
            ] {
                let count = haystack
                    .char_indices()
                    .filter(|&(index, _)| haystack[index..].starts_with(needle))
                    .count();
                prop_assert_eq!(
                    has_multiple_matches(haystack, needle),
                    !needle.is_empty() && count > 1,
                );
            }
        }
    }

    fn context(selected: &str, before: &str, after: &str, page: &str) -> SelectionContext {
        SelectionContext {
            selected: selected.into(),
            before: before.into(),
            after: after.into(),
            page_text: page.into(),
        }
    }

    #[test]
    fn a_unique_short_selection_is_its_own_start() {
        let picked = choose_text_fragment(&context(
            "quick brown",
            "The ",
            " fox",
            "The quick brown fox",
        ));
        assert_eq!(
            picked,
            Some(TextFragment {
                start: "quick brown".into(),
                ..TextFragment::default()
            })
        );
    }

    #[test]
    fn a_partial_word_grows_to_the_whole_word() {
        let picked = choose_text_fragment(&context(
            "uick bro",
            "The q",
            "wn fox",
            "The quick brown fox",
        ))
        .expect("fragment");
        assert_eq!(picked.start, "quick brown");
    }

    #[test]
    fn a_repeated_selection_takes_context_until_it_is_unique() {
        let page = "one cat sat here and two cat sat there";
        let picked = choose_text_fragment(&context("cat", "and two ", " sat there", page))
            .expect("fragment");
        assert_eq!(picked.prefix.as_deref(), Some("two"));
        assert_eq!(picked.start, "cat");
        assert_eq!(picked.suffix.as_deref(), Some("sat"));
    }

    #[test]
    fn a_long_selection_becomes_a_range() {
        let words: Vec<String> = (0..20).map(|n| format!("w{n}")).collect();
        let selected = words.join(" ");
        let picked =
            choose_text_fragment(&context(&selected, "", "", &selected)).expect("fragment");
        assert_eq!(picked.start, "w0 w1 w2");
        assert_eq!(picked.end.as_deref(), Some("w17 w18 w19"));
        assert_eq!(picked.prefix, None);
    }

    #[test]
    fn an_empty_selection_has_no_fragment() {
        assert_eq!(choose_text_fragment(&context(" \n ", "", "", "x")), None);
    }

    #[test]
    fn the_directive_replaces_an_old_one_and_keeps_the_anchor() {
        let fragment = TextFragment {
            prefix: Some("a-b".into()),
            start: "hello world".into(),
            end: Some("bye".into()),
            suffix: Some("c".into()),
        };
        assert_eq!(
            with_text_fragment("https://x.example/p#top:~:text=old", &fragment),
            "https://x.example/p#top:~:text=a%2Db-,hello%20world,bye,-c"
        );
        assert_eq!(
            with_text_fragment("https://x.example/p", &fragment),
            "https://x.example/p#:~:text=a%2Db-,hello%20world,bye,-c"
        );
    }

    fn resolve_fragment(page_text: &str, fragment: &TextFragment) -> Option<String> {
        let page = normalize(page_text).to_lowercase();
        let start = normalize(&fragment.start).to_lowercase();
        let prefix = fragment
            .prefix
            .as_deref()
            .map(|p| normalize(p).to_lowercase())
            .unwrap_or_default();
        let end = fragment
            .end
            .as_deref()
            .map(|e| normalize(e).to_lowercase())
            .unwrap_or_default();
        let suffix = fragment
            .suffix
            .as_deref()
            .map(|s| normalize(s).to_lowercase())
            .unwrap_or_default();
        let head = if prefix.is_empty() {
            start.clone()
        } else {
            format!("{prefix} {start}")
        };
        let head_at = page.find(&head)?;
        let match_start = head_at
            + if prefix.is_empty() {
                0
            } else {
                prefix.len() + 1
            };
        let after_start = match_start + start.len();
        if end.is_empty() {
            if !suffix.is_empty() && !page[after_start..].starts_with(&format!(" {suffix}")) {
                return None;
            }
            return Some(page[match_start..after_start].to_owned());
        }
        let tail = if suffix.is_empty() {
            end.clone()
        } else {
            format!("{end} {suffix}")
        };
        let tail_rel = page[after_start..].find(&tail)?;
        let match_end = after_start + tail_rel + end.len();
        Some(page[match_start..match_end].to_owned())
    }

    #[test]
    fn range_end_grows_past_earlier_repeats_and_heading_ranges_skip_toc() {
        let article = [
            "Contents",
            "History",
            "Function",
            "Security",
            "History",
            "Tim Berners-Lee invented the World Wide Web in 1989 while working at CERN.",
            "Function",
            "The terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing. The Internet is a global system of interconnected computer networks. In contrast, the World Wide Web is a global collection of documents and other resources.",
        ]
        .join("\n");

        let case_a = "The terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing. The Internet is a global system of interconnected computer networks. In contrast, the World Wide Web";
        let picked_a = choose_text_fragment(&context(
            case_a,
            "",
            " is a global collection of documents and other resources.",
            &article,
        ))
        .expect("case A fragment");
        assert_eq!(
            resolve_fragment(&article, &picked_a).as_deref(),
            Some(normalize(case_a).to_lowercase().as_str())
        );

        let case_b = "Function\nThe terms Internet and World Wide Web are often used without much distinction. However, the two terms do not mean the same thing.";
        let picked_b = choose_text_fragment(&context(
            case_b,
            "",
            " The Internet is a global system of interconnected computer networks.",
            &article,
        ))
        .expect("case B fragment");
        assert_eq!(
            resolve_fragment(&article, &picked_b).as_deref(),
            Some(normalize(case_b).to_lowercase().as_str())
        );

        let short_end_page = [
            "The first paragraph introduces the topic.",
            "The quick brown fox jumped over the lazy dog yesterday morning.",
            "Done.",
        ]
        .join("\n");
        let short_end_sel =
            "The quick brown fox jumped over the lazy dog yesterday morning.\nDone.";
        let picked_c = choose_text_fragment(&context(short_end_sel, "", "", &short_end_page))
            .expect("short end fragment");
        assert_eq!(
            resolve_fragment(&short_end_page, &picked_c).as_deref(),
            Some(normalize(short_end_sel).to_lowercase().as_str())
        );

        let repeated_end_page = [
            "Opening paragraph with enough words to start cleanly here.",
            "See above.",
            "Middle notes before the actual end.",
            "See above.",
            "Closing remarks after the selection.",
        ]
        .join("\n");
        let repeated_end_sel = [
            "Opening paragraph with enough words to start cleanly here.",
            "See above.",
            "Middle notes before the actual end.",
            "See above.",
        ]
        .join("\n");
        let picked_d =
            choose_text_fragment(&context(&repeated_end_sel, "", "", &repeated_end_page))
                .expect("repeated end fragment");
        assert_eq!(
            resolve_fragment(&repeated_end_page, &picked_d).as_deref(),
            Some(normalize(&repeated_end_sel).to_lowercase().as_str())
        );
    }
}
