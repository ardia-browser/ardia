use ardia_state::BrowserState;
use ardia_state::omnibox::providers::ExtensionOpen;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::omnibox::url::{display_host, display_url, host_of};

pub const MAX_ROW_TEXT: usize = 300;
const SITE_SEPARATORS: [&str; 5] = [" - ", " \u{2013} ", " \u{2014} ", " | ", " / "];
const PLACEHOLDER_TITLES: [&str; 3] = [
    "just a moment",
    "attention required! | cloudflare",
    "please wait | cloudflare",
];
const TWO_PART_SUFFIX_LABELS: [&str; 6] = ["co", "com", "org", "net", "ac", "gov"];
const MIN_PREFIX_MATCH: usize = 3;

pub fn clip_row_text(text: &str) -> String {
    if text.chars().count() <= MAX_ROW_TEXT {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(MAX_ROW_TEXT).collect();
    clipped.push('…');
    clipped
}

fn without_unread_count(title: &str) -> &str {
    let Some(rest) = title.strip_prefix('(') else {
        return title;
    };
    let Some((count, after)) = rest.split_once(')') else {
        return title;
    };
    let counts = !count.is_empty()
        && count.starts_with(|c: char| c.is_ascii_digit())
        && count
            .chars()
            .all(|c| c.is_ascii_digit() || c == '+' || c == ',');
    match after.strip_prefix(' ') {
        Some(after) if counts && !after.trim().is_empty() => after.trim_start(),
        _ => title,
    }
}

fn site_label(host: &str) -> Option<&str> {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let [.., second, last] = labels.as_slice() else {
        return None;
    };
    if last.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if last.len() == 2 && TWO_PART_SUFFIX_LABELS.contains(second) && labels.len() > 2 {
        return Some(labels[labels.len() - 3]);
    }
    Some(second)
}

fn names_site(suffix: &str, label: &str) -> bool {
    let name: String = suffix
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let label = label.to_lowercase();
    name == label || (label.len() >= MIN_PREFIX_MATCH && name.starts_with(&label))
}

fn without_site_suffix<'a>(title: &'a str, host: &str) -> &'a str {
    let Some(label) = site_label(host) else {
        return title;
    };
    let Some((at, separator)) = SITE_SEPARATORS
        .iter()
        .filter_map(|sep| title.rfind(sep).map(|at| (at, *sep)))
        .max_by_key(|(at, _)| *at)
    else {
        return title;
    };
    let (kept, suffix) = (title[..at].trim_end(), &title[at + separator.len()..]);
    if kept.is_empty() || !names_site(suffix, label) {
        return title;
    }
    kept
}

fn looks_like_url(title: &str, host: &str) -> bool {
    !title.contains(char::is_whitespace)
        && (title.contains("://")
            || title.starts_with("www.")
            || (!host.is_empty() && title.to_lowercase().starts_with(host)))
}

pub fn display_title(title: &str, url: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        return display_url(url);
    }
    let host = display_host(&host_of(url));
    let title = without_unread_count(title);
    let plain = title.to_lowercase().replace(['.', '\u{2026}'], "");
    let placeholder = PLACEHOLDER_TITLES.contains(&plain.as_str());
    if placeholder || looks_like_url(title, &host) {
        return if host.is_empty() {
            display_url(url)
        } else {
            host
        };
    }
    without_site_suffix(title, &host).to_owned()
}

pub fn switches_tab(s: &Suggestion) -> bool {
    matches!(
        s,
        Suggestion::Page {
            tab_id: Some(_),
            ..
        }
    )
}

fn renamed_tab(state: &BrowserState, s: &Suggestion) -> Option<String> {
    let Suggestion::Page {
        tab_id: Some(id), ..
    } = s
    else {
        return None;
    };
    let name = state.tab(id.as_str())?.custom_title.as_deref()?;
    (!name.trim().is_empty()).then(|| clip_row_text(name))
}

fn full_address(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let (authority, tail) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{tail}")
}

pub fn split_row_texts(
    state: &BrowserState,
    items: &[Suggestion],
) -> Vec<(String, Option<String>)> {
    row_texts(state, items)
        .into_iter()
        .zip(items)
        .map(|((title, address), s)| (title, address.or_else(|| suggestion_labels(s).1)))
        .collect()
}

pub fn row_texts(state: &BrowserState, items: &[Suggestion]) -> Vec<(String, Option<String>)> {
    let labels: Vec<_> = items
        .iter()
        .map(|s| {
            let (title, accessory) = suggestion_labels(s);
            (renamed_tab(state, s).unwrap_or(title), accessory)
        })
        .collect();
    let page_url = |s: &Suggestion| match s {
        Suggestion::Page { url, .. } => Some(url.clone()),
        _ => None,
    };
    items
        .iter()
        .zip(&labels)
        .map(|(s, (title, accessory))| {
            let Some(url) = page_url(s).filter(|_| switches_tab(s)) else {
                return (title.clone(), accessory.clone());
            };
            let twins: Vec<_> = items
                .iter()
                .zip(&labels)
                .filter(|(_, (named, _))| named == title)
                .filter_map(|(other, _)| page_url(other).filter(|other| *other != url))
                .collect();
            let short = display_url(&url);
            let address = if twins.iter().any(|twin| display_url(twin) == short) {
                clip_row_text(&full_address(&url))
            } else {
                clip_row_text(&short)
            };
            if twins.is_empty() || address == *title {
                return (title.clone(), None);
            }
            if *title == display_host(&host_of(&url)) {
                return (address, None);
            }
            (title.clone(), Some(address))
        })
        .collect()
}

pub fn suggestion_labels(s: &Suggestion) -> (String, Option<String>) {
    match s {
        Suggestion::Page {
            url,
            title,
            tab_id: Some(_),
            ..
        } => (
            clip_row_text(&display_title(title, url)),
            Some(crate::i18n::t("Switch to Tab").to_owned()),
        ),
        Suggestion::Page { url, title, .. } if title.trim().is_empty() => {
            (clip_row_text(&display_url(url)), None)
        }
        Suggestion::Page {
            url,
            title,
            bookmarked: true,
            ..
        } => (clip_row_text(title), Some(clip_row_text(&display_url(url)))),
        Suggestion::Page { url, title, .. } => (
            clip_row_text(&display_title(title, url)),
            Some(clip_row_text(&display_url(url))),
        ),
        Suggestion::Search {
            query,
            engine,
            bang: true,
            ..
        } => (
            clip_row_text(&crate::i18n::tf(
                "Search {engine} for {query}",
                &[("engine", engine.as_str()), ("query", query.as_str())],
            )),
            None,
        ),
        Suggestion::Search { query, .. } => (clip_row_text(query), None),
        Suggestion::Calc {
            expression, value, ..
        } => (clip_row_text(value), Some(clip_row_text(expression))),
        Suggestion::Action { title, .. } => (clip_row_text(crate::i18n::tr(title)), None),
        Suggestion::Extension { title, open, .. } => (
            clip_row_text(title),
            Some(
                crate::i18n::t(match open {
                    ExtensionOpen::Action => "Open Extension",
                    ExtensionOpen::Options => "Extension Options",
                })
                .to_owned(),
            ),
        ),
        Suggestion::Provider {
            title,
            url,
            subtitle,
            ..
        } => {
            let host =
                ardia_state::omnibox::url::display_host(&ardia_state::omnibox::url::host_of(url));
            let host = if host.is_empty() {
                display_url(url)
            } else {
                host
            };
            let detail = match subtitle {
                Some(subtitle) => format!("{host} · {subtitle}"),
                None => host,
            };
            (clip_row_text(title), Some(clip_row_text(&detail)))
        }
    }
}

pub fn destination_label(s: Option<&Suggestion>) -> String {
    match s {
        Some(Suggestion::Search { engine, .. }) => engine.clone(),
        Some(Suggestion::Calc { .. }) => crate::i18n::t("Copy").to_owned(),
        _ => crate::i18n::t("Go").to_owned(),
    }
}

pub fn removable_url(s: Option<&Suggestion>) -> Option<&str> {
    match s {
        Some(Suggestion::Page {
            url,
            visited: true,
            tab_id: None,
            ..
        }) => Some(url),
        _ => None,
    }
}

pub fn preview_text(s: Option<&Suggestion>) -> Option<String> {
    match s {
        Some(Suggestion::Search { query, .. }) => Some(query.clone()),
        Some(Suggestion::Page { url, .. }) => Some(display_url(url)),
        _ => None,
    }
}

pub fn row_hint(s: &Suggestion) -> Option<String> {
    match s {
        Suggestion::Action { hint, .. } => hint.clone(),
        Suggestion::Provider { provider, .. } => Some(provider.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::TabId;

    fn page(title: &str, tab: Option<&str>, visited: bool) -> Suggestion {
        Suggestion::Page {
            url: "https://github.com/ardia".into(),
            title: title.into(),
            favicon: None,
            tab_id: tab.map(TabId::new),
            bookmarked: false,
            visited,
        }
    }

    #[test]
    fn page_detail_trims_only_a_final_path_slash() {
        let mut suggestion = page("Example", None, true);
        for trail in ["/x?q=/", "/x#/foo/"] {
            if let Suggestion::Page { url, .. } = &mut suggestion {
                *url = format!("https://a.example{trail}");
            }
            assert_eq!(
                suggestion_labels(&suggestion).1,
                Some(format!("a.example{trail}"))
            );
        }
    }

    #[test]
    fn rows_read_like_the_old_command_bar() {
        assert_eq!(
            suggestion_labels(&page("Ardia", Some("t1"), false)),
            ("Ardia".into(), Some("Switch to Tab".into()))
        );
        assert_eq!(
            suggestion_labels(&page("Ardia", None, true)),
            ("Ardia".into(), Some("github.com/ardia".into()))
        );
        assert_eq!(
            suggestion_labels(&page("", None, true)),
            ("github.com/ardia".into(), None)
        );
        assert_eq!(
            suggestion_labels(&page(" \t ", None, false)),
            ("github.com/ardia".into(), None)
        );
        assert_eq!(
            suggestion_labels(&page("   ", Some("t1"), false)),
            ("github.com/ardia".into(), Some("Switch to Tab".into()))
        );
        let bang = Suggestion::Search {
            query: "cats".into(),
            url: String::new(),
            engine: "YouTube".into(),
            suggested: false,
            bang: true,
        };
        assert_eq!(
            suggestion_labels(&bang).0,
            "Search YouTube for cats".to_owned()
        );
        let calc = Suggestion::Calc {
            expression: "2+2".into(),
            value: "4".into(),
            url: String::new(),
        };
        assert_eq!(suggestion_labels(&calc), ("4".into(), Some("2+2".into())));
        assert_eq!(destination_label(Some(&calc)), "Copy");
        assert_eq!(destination_label(Some(&bang)), "YouTube");
        assert_eq!(destination_label(None), "Go");
    }

    #[test]
    fn page_titles_read_clean_without_changing_what_is_stored() {
        let rows = [
            ("(775) YouTube", "https://www.youtube.com/", "YouTube"),
            (
                "(3) Inbox - Gmail",
                "https://mail.google.com/mail",
                "Inbox - Gmail",
            ),
            ("(99+) Home / X", "https://x.com/home", "Home"),
            (
                "Q3 launch board \u{2013} Figma",
                "https://www.figma.com/file/1",
                "Q3 launch board",
            ),
            (
                "ardia-browser/ardia | GitHub",
                "https://github.com/ardia-browser/ardia",
                "ardia-browser/ardia",
            ),
            (
                "How to sort \u{2014} Stack Overflow",
                "https://stackoverflow.com/q/1",
                "How to sort",
            ),
            (
                "Weekly notes - Google Docs",
                "https://docs.google.com/document/d/1",
                "Weekly notes",
            ),
            (
                "BBC News - Home",
                "https://www.bbc.co.uk/news",
                "BBC News - Home",
            ),
            (
                "Top stories - BBC News",
                "https://www.bbc.co.uk/news",
                "Top stories",
            ),
            ("Dune - Xylophone", "https://x.com/a", "Dune - Xylophone"),
            (
                "Rust - Wikipedia",
                "https://en.wikipedia.org/wiki/Rust",
                "Rust",
            ),
            ("- YouTube", "https://youtube.com/watch", "- YouTube"),
            (
                "Pricing - Linear",
                "https://example.com/pricing",
                "Pricing - Linear",
            ),
            (
                "Just a moment...",
                "https://docs.example/guide",
                "docs.example",
            ),
            (
                "docs.example/guide/intro",
                "https://docs.example/guide/intro",
                "docs.example",
            ),
            (
                "https://docs.example/a",
                "https://docs.example/a",
                "docs.example",
            ),
            ("", "https://github.com/ardia/", "github.com/ardia"),
            ("   ", "https://github.com/ardia", "github.com/ardia"),
            ("(12)", "https://example.com", "(12)"),
            (
                "Notes (2) - draft",
                "file:///tmp/notes.html",
                "Notes (2) - draft",
            ),
            (
                "Report - Ardia",
                "file:///tmp/report.html",
                "Report - Ardia",
            ),
            (
                "Build log - 1",
                "http://127.0.0.1:8080/log",
                "Build log - 1",
            ),
        ];
        for (title, url, shown) in rows {
            assert_eq!(display_title(title, url), shown, "{title:?} at {url}");
            let row = Suggestion::Page {
                url: url.into(),
                title: title.into(),
                favicon: None,
                tab_id: Some(TabId::new("t")),
                bookmarked: false,
                visited: false,
            };
            assert_eq!(suggestion_labels(&row).0, shown, "{title:?} at {url}");
        }
    }

    #[test]
    fn open_tabs_that_would_read_the_same_show_what_tells_them_apart() {
        type Tabs = &'static [(&'static str, &'static str)];
        type Shown = &'static [(&'static str, Option<&'static str>)];
        let rows: [(Tabs, Shown); 7] = [
            (
                &[
                    ("127.0.0.1:8898/4.html", "http://127.0.0.1:8898/4.html"),
                    ("Just a moment...", "http://127.0.0.1:8898/5.html"),
                ],
                &[
                    ("127.0.0.1:8898/4.html", None),
                    ("127.0.0.1:8898/5.html", None),
                ],
            ),
            (
                &[
                    ("(2) Inbox", "https://mail.example/a"),
                    ("Inbox", "https://mail.example/b"),
                    ("Notes", "https://mail.example/c"),
                ],
                &[
                    ("Inbox", Some("mail.example/a")),
                    ("Inbox", Some("mail.example/b")),
                    ("Notes", None),
                ],
            ),
            (
                &[("Just a moment...", "http://127.0.0.1:8898")],
                &[("127.0.0.1", None)],
            ),
            (
                &[
                    ("Inbox", "https://a.example"),
                    ("Inbox", "https://a.example"),
                ],
                &[("Inbox", None), ("Inbox", None)],
            ),
            (
                &[
                    ("http://example.com/", "http://example.com/"),
                    ("https://example.com/", "https://example.com/"),
                    ("https://www.example.com/", "https://me:pw@www.example.com/"),
                ],
                &[
                    ("http://example.com/", None),
                    ("https://example.com/", None),
                    ("https://www.example.com/", None),
                ],
            ),
            (
                &[
                    ("https://example.com/docs", "https://example.com/docs"),
                    ("https://example.com/docs/", "https://example.com/docs/"),
                ],
                &[
                    ("https://example.com/docs", None),
                    ("https://example.com/docs/", None),
                ],
            ),
            (
                &[
                    ("Docs", "https://example.com/docs"),
                    ("Docs", "https://example.com/docs/"),
                    ("Docs", "https://example.com/more"),
                ],
                &[
                    ("Docs", Some("https://example.com/docs")),
                    ("Docs", Some("https://example.com/docs/")),
                    ("Docs", Some("example.com/more")),
                ],
            ),
        ];
        for (tabs, shown) in rows {
            let items: Vec<_> = tabs
                .iter()
                .enumerate()
                .map(|(at, (title, url))| Suggestion::Page {
                    url: (*url).into(),
                    title: (*title).into(),
                    favicon: None,
                    tab_id: Some(TabId::new(format!("t{at}"))),
                    bookmarked: false,
                    visited: false,
                })
                .collect();
            let shown: Vec<_> = shown
                .iter()
                .map(|(title, detail)| ((*title).to_owned(), detail.map(str::to_owned)))
                .collect();
            assert_eq!(row_texts(&BrowserState::default(), &items), shown);
        }
    }

    #[test]
    fn only_visited_rows_that_are_not_open_tabs_can_be_removed() {
        assert!(removable_url(Some(&page("a", None, true))).is_some());
        assert!(removable_url(Some(&page("a", Some("t"), true))).is_none());
        assert!(removable_url(Some(&page("a", None, false))).is_none());
    }

    #[test]
    fn long_titles_are_clipped_with_an_ellipsis() {
        let long = "x".repeat(400);
        let clipped = clip_row_text(&long);
        assert_eq!(clipped.chars().count(), MAX_ROW_TEXT + 1);
        assert!(clipped.ends_with('…'));
    }
}
