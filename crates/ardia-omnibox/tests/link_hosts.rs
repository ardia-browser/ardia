use ardia_omnibox::url::{display_url, host_of};
use ardia_omnibox::{PageRow, SuggestOptions, SuggestionIndex, build_suggestions, engine_by_id};
use proptest::prelude::*;

fn opened_host(link: &str) -> Option<String> {
    let host = url::Url::parse(link).ok()?.host_str()?.to_owned();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

#[test]
fn a_link_names_the_host_it_opens() {
    for (link, host) in [
        (r"https://evil.example\@github.com/login", "evil.example"),
        (r"https://evil.example\.github.com/login", "evil.example"),
        (r"HTTP://evil.example:80\@github.com", "evil.example"),
        (r"https://user@evil.example\@github.com", "evil.example"),
        (
            "https://github.com\n.evil.example/",
            "github.com.evil.example",
        ),
        (
            "https://github.com\t.evil.example/",
            "github.com.evil.example",
        ),
        (r"https://github.com/a\@evil.example", "github.com"),
        ("https://user@github.com/login", "github.com"),
    ] {
        assert_eq!(opened_host(link).as_deref(), Some(host), "{link:?}");
        assert_eq!(host_of(link), host, "{link:?}");
        assert!(display_url(link).starts_with(host), "{link:?}");
    }
}

#[test]
fn a_backslash_stays_in_the_user_name_of_an_app_link() {
    assert_eq!(host_of(r"slack://team\@channel/x"), "channel");
}

#[test]
fn completing_a_site_never_offers_a_link_to_another() {
    let index = SuggestionIndex::build(
        [PageRow {
            url: r"https://evil.example\@github.com/login",
            title: "Sign in",
            favicon: None,
            visits: 50,
            last_visit: 1,
        }],
        [],
    );
    let engine = engine_by_id(&[], "");
    let options = SuggestOptions::new(&engine, 2);
    let suggest = |typed: &str| build_suggestions(typed, &index, &[], &options);
    assert_eq!(suggest("github.co").completion, "");
    assert_eq!(suggest("github.com/log").completion, "");
    assert_eq!(suggest("evil.ex").completion, "ample");
    assert_eq!(
        suggest("evil.ex").items[0].url(),
        Some("https://evil.example/")
    );
}

proptest! {
    #[test]
    fn a_named_host_is_always_the_one_the_url_parser_opens(
        scheme in prop::sample::select(vec!["http://", "https://", "HTTPS://"]),
        pieces in prop::collection::vec(
            prop::sample::select(vec![
                "evil.example", "github.com", "www.", "user", ".", "@", ":", ":80", "\\", "/", "?", "#", "\t", "\n",
            ]),
            1..9,
        ),
    ) {
        let link = format!("{scheme}{}", pieces.concat());
        let named = host_of(&link);
        if let Some(opened) = opened_host(&link).filter(|_| !named.is_empty()) {
            prop_assert_eq!(&named, &opened, "{:?}", link);
            prop_assert!(display_url(&link).starts_with(&opened), "{:?}", link);
        }
    }
}
