use ardia_omnibox::{
    InputKind, PageRow, PasteAction, SuggestOptions, SuggestionIndex, build_suggestions,
    calc::format_number, classify, classify_paste, clean_url, engine_by_id, fixup_url,
    host_idn::display_host,
};

fn history() -> SuggestionIndex {
    SuggestionIndex::build(
        [PageRow {
            url: "https://example.org/path",
            title: "Example",
            favicon: None,
            visits: u32::MAX,
            last_visit: i64::MAX,
        }],
        [],
    )
}

#[test]
fn future_visits_have_zero_age_even_at_clock_extremes() {
    let index = history();
    let engine = engine_by_id(&[], "");
    let ranked = |now| build_suggestions("exam", &index, &[], &SuggestOptions::new(&engine, now));
    assert_eq!(ranked(i64::MIN), ranked(i64::MAX));
}

#[test]
fn excessive_precision_preserves_the_value() {
    assert_eq!(format_number(1.25, usize::MAX), "1.25");
}

#[test]
fn generated_queries_and_urls_stay_within_the_row_limit() {
    let index = history();
    let engine = engine_by_id(&[], "");
    let mut options = SuggestOptions::new(&engine, 42);
    for n in 0..12_000u32 {
        let bytes = n.to_le_bytes();
        let text = String::from_utf8_lossy(&bytes);
        let prefix = [
            "", "?", "https://", "xn--", "file:///", "例え/", "=(", "\0#",
        ][n as usize % 8];
        let input = format!("{prefix}{text}?&&a={n}#%ff");
        let _ = (
            classify(&input),
            classify_paste(&input),
            fixup_url(&input),
            clean_url(&input),
        );
        options.limit = n as usize % 9;
        let result = build_suggestions(&input, &index, &[], &options);
        assert!(result.items.len() <= options.limit);
    }
    for input in [
        "",
        "&&&",
        " \t\0 ",
        "xn--zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
    ] {
        let _ = (
            display_host(input),
            classify(input),
            build_suggestions(input, &index, &[], &options),
        );
    }
    let url = format!("https://example.org/{}?a=1", "界".repeat(350_000));
    assert_eq!(clean_url(&url), url);
    assert_eq!(fixup_url(&url).as_deref(), Some(url.as_str()));
}

#[test]
fn text_no_host_can_hold_is_searched() {
    for typed in [
        "ｈｔｔｐｓ：／／google.com",
        "ｈｔｔｐｓ：／／google.com/",
        "user＠example.com",
        "good.com＠evil.com/",
        "good.com／x.com",
        "google.com：8080.com",
        "google.com？q.com",
        "google.com＃top.com",
        "a％2f.com",
        "［::1］.com",
        "a＼b.com",
        "c\u{2100}t.com",
        "a\u{fe6b}example.com",
        "https://user＠example.com",
        "https://user＠example.com/",
        "https://good.com／x.com",
        "http://google.com：8080/",
        "https://me@good.com／x.com",
        "ftp://good.com／x.com",
        "https://good.com＼x.com",
        "https://good.com＼x.com\\a",
        "https://bücher%2Fx.de/",
        "https://good.com%EF%BC%8Fx.com/",
        "https://user%EF%BC%A0example.com",
        "https://a%FF.com",
        "9lives.яндекс.ישראל",
        "9lives.яндекс.ישראל:8080/x",
        "https://9lives.яндекс.ישראל/",
    ] {
        assert_eq!(fixup_url(typed), None, "{typed}");
        assert_eq!(classify(typed), InputKind::Search(typed.into()), "{typed}");
        assert_eq!(
            classify_paste(typed),
            Some(PasteAction::Search(typed.into())),
            "{typed}"
        );
    }
}

#[test]
fn hosts_in_other_scripts_still_open() {
    for host in [
        "bücher.de",
        "你好.世界",
        "ありがとう.みんな",
        "пример.рф",
        "مثال.إختبار/",
        "i❤.ws",
        "BÜCHER.DE",
        "straße.de",
        "яндекс.ישראל",
    ] {
        let url = format!("https://{host}");
        assert_eq!(fixup_url(host).as_deref(), Some(&*url), "{host}");
    }
    let path = "example.com/ａ：ｂ／ｃ＠ｄ";
    assert_eq!(fixup_url(path), Some(format!("https://{path}")));
    for typed in [
        "https://bücher.de",
        "https://bücher%2Ede/",
        "https://b%C3%BCcher.de/",
        "https://example.com\\ａ：ｂ",
        "https:\\\\bücher.de\\ａ：ｂ",
        "http://你好.世界/ａ：ｂ",
        "https://user@例え。jp/",
        "https://bücher.de:8443/?q=ａ＠ｂ",
        "file:///Users/名前／x",
    ] {
        assert_eq!(fixup_url(typed).as_deref(), Some(typed), "{typed}");
    }
}

#[test]
fn a_fullwidth_separator_never_reaches_the_engine_as_part_of_a_host() {
    let pieces = ["a", "com", "1", "你好", "localhost"];
    for separator in "：／＠？＃［］＼％＜＞＾｜".chars() {
        for first in pieces {
            for second in pieces {
                for tail in ["", "/", ":80", "/a?b=c", "#d"] {
                    for typed in [
                        format!("{first}{separator}{second}.com{tail}"),
                        format!("{first}.com{separator}{second}{tail}"),
                        format!("https://{first}.com{separator}{second}{tail}"),
                    ] {
                        assert_eq!(fixup_url(&typed), None, "{typed}");
                    }
                }
            }
        }
    }
}
