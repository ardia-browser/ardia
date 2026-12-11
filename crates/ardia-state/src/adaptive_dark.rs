use indexmap::IndexMap;

use crate::settings::SettingsPatch;
use crate::state::BrowserState;

pub const MAX_SITES: usize = 4096;
pub const MAX_HOST_BYTES: usize = 253;
pub const SITES_KEY: &str = "adaptiveDarkModeSites";
pub const SETTING_KEY: &str = "adaptiveDarkMode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteChoice {
    Default,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleSiteError {
    InvalidSite,
    LimitReached,
}

pub fn site_of(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host.starts_with('[') {
        format!("{}]", host.split(']').next()?)
    } else {
        host.split(':').next()?.to_owned()
    };
    valid_site(&host).then_some(host)
}

pub fn valid_site(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST_BYTES
        && host.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']')
        })
}

pub fn covers_url(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("file://")
}

pub fn site_choice(state: &BrowserState, url: &str) -> SiteChoice {
    let Some(site) = site_of(url) else {
        return SiteChoice::Default;
    };
    match state.settings.adaptive_dark_mode_sites.get(&site) {
        Some(true) => SiteChoice::On,
        Some(false) => SiteChoice::Off,
        None => SiteChoice::Default,
    }
}

pub fn chosen_for(state: &BrowserState, url: &str) -> bool {
    match site_choice(state, url) {
        SiteChoice::On => true,
        SiteChoice::Off => false,
        SiteChoice::Default => state.settings.adaptive_dark_mode,
    }
}

pub fn adapts(state: &BrowserState, url: &str, app_dark: bool) -> bool {
    app_dark && covers_url(url) && chosen_for(state, url)
}

pub fn sites_with(
    sites: &IndexMap<String, bool>,
    site: &str,
    on: bool,
    everywhere: bool,
) -> IndexMap<String, bool> {
    let mut next = sites.clone();
    if on == everywhere {
        next.shift_remove(site);
    } else {
        next.insert(site.to_owned(), on);
    }
    next
}

pub fn toggle_site_patch(
    state: &BrowserState,
    url: &str,
) -> Result<(SettingsPatch, bool), ToggleSiteError> {
    let site = site_of(url).ok_or(ToggleSiteError::InvalidSite)?;
    let on = !chosen_for(state, url);
    let settings = &state.settings;
    if on != settings.adaptive_dark_mode
        && !settings.adaptive_dark_mode_sites.contains_key(&site)
        && settings.adaptive_dark_mode_sites.len() >= MAX_SITES
    {
        return Err(ToggleSiteError::LimitReached);
    }
    let sites = sites_with(
        &settings.adaptive_dark_mode_sites,
        &site,
        on,
        settings.adaptive_dark_mode,
    );
    Ok((SettingsPatch::new().set(SITES_KEY, sites), on))
}

pub(crate) fn normalize_sites(sites: IndexMap<String, bool>) -> IndexMap<String, bool> {
    let mut normalized = IndexMap::new();
    for (mut site, on) in sites {
        if !valid_site(&site) {
            continue;
        }
        site.make_ascii_lowercase();
        if normalized.len() < MAX_SITES || normalized.contains_key(&site) {
            normalized.insert(site, on);
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, SettingsMeta};

    fn state_with(everywhere: bool, sites: &[(&str, bool)]) -> BrowserState {
        BrowserState {
            settings: Settings {
                adaptive_dark_mode: everywhere,
                adaptive_dark_mode_sites: sites
                    .iter()
                    .map(|(s, on)| ((*s).to_owned(), *on))
                    .collect(),
                ..Settings::default()
            }
            .into(),
            ..BrowserState::default()
        }
    }

    #[test]
    fn a_site_is_its_exact_lowercase_host() {
        assert_eq!(
            site_of("https://Docs.Example.com/a?b#c").as_deref(),
            Some("docs.example.com")
        );
        assert_eq!(
            site_of("http://user:pw@example.com:8080/").as_deref(),
            Some("example.com")
        );
        assert_eq!(site_of("http://[::1]:3000/").as_deref(), Some("[::1]"));
        assert_eq!(site_of("file:///tmp/a.html"), None);
        assert_eq!(site_of("ardia://settings"), None);
        assert_eq!(site_of("https://"), None);
        assert_eq!(site_of(&format!("https://{}.com/", "a".repeat(260))), None);
    }

    #[test]
    fn the_default_is_off_and_dark_mode_is_required() {
        let state = state_with(false, &[]);
        assert!(!state.settings.adaptive_dark_mode);
        assert!(!adapts(&state, "https://example.com/", true));
        let on = state_with(true, &[]);
        assert!(adapts(&on, "https://example.com/", true));
        assert!(adapts(&on, "file:///tmp/page.html", true));
        assert!(!adapts(&on, "https://example.com/", false));
        assert!(!adapts(&on, "ardia://settings", true));
        assert!(!adapts(&on, "chrome-extension://abc/popup.html", true));
    }

    #[test]
    fn a_site_choice_beats_the_default_both_ways() {
        let state = state_with(true, &[("off.example", false), ("on.example", true)]);
        assert_eq!(site_choice(&state, "https://off.example/"), SiteChoice::Off);
        assert!(!adapts(&state, "https://off.example/x", true));
        let off = state_with(false, &[("on.example", true)]);
        assert!(adapts(&off, "https://on.example/", true));
        assert!(!adapts(&off, "https://other.example/", true));
    }

    #[test]
    fn toggling_a_site_back_to_the_default_forgets_it() {
        let state = state_with(true, &[]);
        let (patch, on) = toggle_site_patch(&state, "https://news.example/").unwrap();
        assert!(!on);
        assert_eq!(
            patch.get(SITES_KEY),
            Some(&serde_json::json!({"news.example": false}))
        );
        let chosen = state_with(true, &[("news.example", false)]);
        let (patch, on) = toggle_site_patch(&chosen, "https://news.example/").unwrap();
        assert!(on);
        assert_eq!(patch.get(SITES_KEY), Some(&serde_json::json!({})));
        assert_eq!(
            toggle_site_patch(&state, "ardia://settings"),
            Err(ToggleSiteError::InvalidSite)
        );
    }

    #[test]
    fn the_site_list_is_capped_for_new_sites_only() {
        let sites: Vec<(String, bool)> = (0..MAX_SITES)
            .map(|i| (format!("s{i}.example"), true))
            .collect();
        let refs: Vec<(&str, bool)> = sites.iter().map(|(s, on)| (s.as_str(), *on)).collect();
        let full = state_with(false, &refs);
        assert_eq!(
            toggle_site_patch(&full, "https://new.example/"),
            Err(ToggleSiteError::LimitReached)
        );
        assert!(toggle_site_patch(&full, "https://s1.example/").is_ok());
    }

    #[test]
    fn saved_and_synced_site_lists_are_normalized_before_use() {
        let mut sites = IndexMap::from([
            ("bad host/".to_owned(), true),
            ("UPPER.EXAMPLE".to_owned(), false),
            ("upper.example".to_owned(), true),
        ]);
        sites.extend((1..MAX_SITES).map(|i| (format!("s{i}.example"), true)));
        sites.insert("overflow.example".to_owned(), false);
        let raw = serde_json::json!({ (SITES_KEY): sites });
        let loaded = Settings::from_value(Some(&raw));
        let mut patched = Settings::default();
        let patch = SettingsPatch::new().set(SITES_KEY, &raw[SITES_KEY]);
        assert!(
            patched
                .apply(&mut SettingsMeta::default(), &patch, true, false)
                .rejected
                .is_empty()
        );
        let sites = &loaded.adaptive_dark_mode_sites;
        assert_eq!(sites, &patched.adaptive_dark_mode_sites);
        assert_eq!(sites.len(), MAX_SITES);
        assert!(!sites.contains_key("bad host/"));
        assert_eq!(sites.get("upper.example"), Some(&true));
        assert!(!sites.contains_key("UPPER.EXAMPLE"));
        assert!(!sites.contains_key("overflow.example"));
    }
}
