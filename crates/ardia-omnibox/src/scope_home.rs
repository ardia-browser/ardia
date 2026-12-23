use crate::engines::template_host;
use crate::site_search::{ScopeKind, SearchScope};
use crate::url::{fixup_url, host_of, search_url_for};

pub fn scope_home_url(scope: &SearchScope, from: &str) -> Option<String> {
    if scope.kind == ScopeKind::Provider || scope.host.is_empty() {
        return None;
    }
    typed_address_in_scope(scope, from.trim())
        .or_else(|| template_home(scope))
        .or_else(|| Some(format!("https://{}/", scope.host)))
}

fn typed_address_in_scope(scope: &SearchScope, from: &str) -> Option<String> {
    let url = fixup_url(from)
        .or_else(|| (scope.kind == ScopeKind::History).then(|| format!("https://{from}")))?;
    let host = host_of(&url).to_lowercase();
    let within = host == scope.host
        || host
            .strip_suffix(&scope.host)
            .is_some_and(|prefix| prefix.ends_with('.'));
    within.then_some(url)
}

fn template_home(scope: &SearchScope) -> Option<String> {
    if template_host(&scope.url) != scope.host {
        return None;
    }
    let search = url::Url::parse(&search_url_for(&scope.url, "")).ok()?;
    Some(format!("{}/", search.origin().ascii_serialization()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::built_in_engines;
    use crate::site_search::{ScopeSources, find_scope};

    #[test]
    fn an_empty_site_search_opens_the_typed_address_or_the_site() {
        let engines = built_in_engines();
        let hosts = vec!["docs.rs".to_owned(), "wiki.zzzz".to_owned()];
        let s = ScopeSources {
            engines: &engines,
            custom_sites: &[],
            hosts: &hosts,
            providers: &[],
            hosts_sorted: false,
        };
        for (from, home) in [
            (
                "github.com/mantrakp04/ardia",
                "https://github.com/mantrakp04/ardia",
            ),
            (
                "https://www.youtube.com/feed/history",
                "https://www.youtube.com/feed/history",
            ),
            (
                "gist.github.com/mantrakp04",
                "https://gist.github.com/mantrakp04",
            ),
            ("github", "https://github.com/"),
            ("maps", "https://maps.google.com/"),
            ("google", "https://www.google.com/"),
            ("claude", "https://claude.ai/"),
            ("docs.rs/serde", "https://docs.rs/serde"),
            ("wiki.zzzz/page", "https://wiki.zzzz/page"),
        ] {
            let scope = find_scope(from, &s).expect(from);
            for from in [from.to_owned(), format!("{from} ")] {
                assert_eq!(
                    scope_home_url(&scope, &from).as_deref(),
                    Some(home),
                    "{from:?}"
                );
            }
        }
    }

    #[test]
    fn an_empty_site_search_never_leaves_the_site_its_chip_names() {
        let scope = SearchScope {
            kind: ScopeKind::Engine,
            name: "Notes".into(),
            host: "notes.example".into(),
            url: "http://notes.example:8080/find?q=%s".into(),
            engine_id: Some("notes".into()),
            provider_id: None,
            custom_site_id: None,
            brand_color: None,
        };
        for from in ["n", "elsewhere.com", "fakenotes.example", ""] {
            assert_eq!(
                scope_home_url(&scope, from).as_deref(),
                Some("http://notes.example:8080/"),
                "{from:?}"
            );
        }
        let provider = SearchScope {
            kind: ScopeKind::Provider,
            ..scope
        };
        assert_eq!(scope_home_url(&provider, "notes.example"), None);
    }
}
