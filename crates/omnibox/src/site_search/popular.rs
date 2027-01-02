use super::{ScopeKind, SearchScope, keyword_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteSearch {
    pub host: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub keyword: Option<&'static str>,
    pub short_names: &'static [&'static str],
}

const fn site(host: &'static str, name: &'static str, url: &'static str) -> SiteSearch {
    SiteSearch {
        host,
        name,
        url,
        keyword: None,
        short_names: &[],
    }
}

const fn keyed(
    host: &'static str,
    name: &'static str,
    url: &'static str,
    keyword: &'static str,
) -> SiteSearch {
    SiteSearch {
        keyword: Some(keyword),
        ..site(host, name, url)
    }
}

const fn short(
    host: &'static str,
    name: &'static str,
    url: &'static str,
    short_names: &'static [&'static str],
) -> SiteSearch {
    SiteSearch {
        short_names,
        ..site(host, name, url)
    }
}

pub const POPULAR_SITE_SEARCHES: &[SiteSearch] = &[
    short(
        "youtube.com",
        "YouTube",
        "https://www.youtube.com/results?search_query=%s",
        &["yt"],
    ),
    short(
        "wikipedia.org",
        "Wikipedia",
        "https://en.wikipedia.org/w/index.php?search=%s",
        &["wiki"],
    ),
    short(
        "github.com",
        "GitHub",
        "https://github.com/search?q=%s",
        &["gh"],
    ),
    site("amazon.com", "Amazon", "https://www.amazon.com/s?k=%s"),
    short(
        "reddit.com",
        "Reddit",
        "https://www.reddit.com/search/?q=%s",
        &["rd"],
    ),
    short("x.com", "X", "https://x.com/search?q=%s", &["tw"]),
    site("twitter.com", "X", "https://x.com/search?q=%s"),
    site(
        "stackoverflow.com",
        "Stack Overflow",
        "https://stackoverflow.com/search?q=%s",
    ),
    short(
        "npmjs.com",
        "npm",
        "https://www.npmjs.com/search?q=%s",
        &["npm"],
    ),
    keyed(
        "maps.google.com",
        "Google Maps",
        "https://www.google.com/maps/search/%s",
        "maps",
    ),
    keyed(
        "drive.google.com",
        "Google Drive",
        "https://drive.google.com/drive/search?q=%s",
        "drive",
    ),
    keyed(
        "mail.google.com",
        "Gmail",
        "https://mail.google.com/mail/u/0/#search/%s",
        "gmail",
    ),
    site("imdb.com", "IMDb", "https://www.imdb.com/find/?q=%s"),
    site(
        "open.spotify.com",
        "Spotify",
        "https://open.spotify.com/search/%s",
    ),
    short(
        "spotify.com",
        "Spotify",
        "https://open.spotify.com/search/%s",
        &["sp"],
    ),
    short(
        "twitch.tv",
        "Twitch",
        "https://www.twitch.tv/search?term=%s",
        &["ttv"],
    ),
    site(
        "linkedin.com",
        "LinkedIn",
        "https://www.linkedin.com/search/results/all/?keywords=%s",
    ),
    site(
        "ebay.com",
        "eBay",
        "https://www.ebay.com/sch/i.html?_nkw=%s",
    ),
    site(
        "pinterest.com",
        "Pinterest",
        "https://www.pinterest.com/search/pins/?q=%s",
    ),
    short(
        "news.ycombinator.com",
        "Hacker News",
        "https://hn.algolia.com/?q=%s",
        &["hn", "hackernews"],
    ),
    short(
        "developer.mozilla.org",
        "MDN",
        "https://developer.mozilla.org/en-US/search?q=%s",
        &["mdn"],
    ),
    site(
        "figma.com",
        "Figma",
        "https://www.figma.com/files/search?q=%s",
    ),
    site("notion.so", "Notion", "https://www.notion.so/search?q=%s"),
    site(
        "apps.apple.com",
        "App Store",
        "https://www.apple.com/us/search/%s?src=serp",
    ),
    keyed(
        "translate.google.com",
        "Google Translate",
        "https://translate.google.com/?text=%s",
        "translate",
    ),
];

pub(super) fn popular_host(keyword: &str) -> bool {
    let key = keyword_key(keyword);
    POPULAR_SITE_SEARCHES.iter().any(|s| s.host == key)
}

pub(super) fn popular_scope(site: &SiteSearch) -> SearchScope {
    SearchScope {
        kind: ScopeKind::Site,
        name: site.name.to_owned(),
        host: site.host.to_owned(),
        url: site.url.to_owned(),
        engine_id: None,
        provider_id: None,
        custom_site_id: None,
        brand_color: None,
    }
}

pub fn short_name_host(typed: &str) -> Option<&'static str> {
    let typed = typed.trim();
    POPULAR_SITE_SEARCHES
        .iter()
        .find(|s| s.short_names.iter().any(|n| n.eq_ignore_ascii_case(typed)))
        .map(|s| s.host)
}
