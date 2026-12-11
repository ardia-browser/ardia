use crate::omnibox::url::fixup_url;
use crate::settings::{NewTabOpens, Settings};

pub fn home_address(typed: &str) -> Option<String> {
    let url = fixup_url(typed.trim())?;
    let lower = url.to_ascii_lowercase();
    let web = ["http://", "https://"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|first| !"/?#".contains(first))
    });
    let page = lower
        .strip_prefix("ardia://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|page| !page.is_empty());
    (web || url == "about:blank" || extension_page(&url) || page).then_some(url)
}

fn extension_page(url: &str) -> bool {
    url.strip_prefix("chrome-extension://").is_some_and(|rest| {
        let id_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        id_len == 32 && rest[..id_len].bytes().all(|b| (b'a'..=b'p').contains(&b))
    })
}

pub fn home_url(settings: &Settings) -> Option<String> {
    if settings.new_tab_opens() != NewTabOpens::Page {
        return None;
    }
    home_address(&settings.new_tab_url)
}

pub fn home_page_target(settings: &Settings) -> Option<String> {
    home_address(&settings.home_page_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SettingsMeta, SettingsPatch};

    fn with(patch: SettingsPatch) -> Settings {
        let mut settings = Settings::default();
        settings.apply(&mut SettingsMeta::default(), &patch, false, false);
        settings
    }

    #[test]
    fn a_saved_address_opens_only_while_new_tabs_open_a_page() {
        assert_eq!(home_url(&Settings::default()), None);
        let set = with(SettingsPatch::new().set("newTabUrl", "example.com"));
        assert_eq!(home_url(&set).as_deref(), Some("https://example.com"));
        let bar = with(
            SettingsPatch::new()
                .set("newTabUrl", "example.com")
                .set("newTabOpens", "commandBar"),
        );
        assert_eq!(home_url(&bar), None);
        let minimal = with(
            SettingsPatch::new()
                .set("newTabUrl", "example.com")
                .set("minimalismMode", true),
        );
        assert_eq!(home_url(&minimal), None);
    }

    #[test]
    fn an_extensions_page_is_a_home_and_a_malformed_id_is_refused() {
        let cadran = "chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/app/app.html";
        assert_eq!(home_address(cadran).as_deref(), Some(cadran));
        assert_eq!(
            home_address(&cadran.replace("chrome-extension", "CHROME-EXTENSION")).as_deref(),
            Some(cadran)
        );
        assert_eq!(
            home_address("chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa").as_deref(),
            Some("chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa")
        );
        let zs = format!("chrome-extension://{}/app.html", "z".repeat(32));
        let long = "chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoax/app.html";
        for bad in [
            "chrome-extension://short/app.html",
            zs.as_str(),
            long,
            "chrome-extension://",
        ] {
            assert_eq!(home_address(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_web_pages_blank_and_ardia_pages_are_homes() {
        assert_eq!(home_address("about:blank").as_deref(), Some("about:blank"));
        assert!(home_address("javascript:alert(1)").is_none());
        assert!(home_address("").is_none());
    }

    #[test]
    fn the_home_page_is_its_own_valid_address_and_never_the_new_tab_one() {
        assert_eq!(home_page_target(&Settings::default()), None);
        let own = with(SettingsPatch::new().set("homePageUrl", "example.org"));
        assert_eq!(
            home_page_target(&own).as_deref(),
            Some("https://example.org")
        );
        let only_new_tab = with(SettingsPatch::new().set("newTabUrl", "example.com"));
        assert_eq!(home_page_target(&only_new_tab), None);
        let both = with(
            SettingsPatch::new()
                .set("homePageUrl", "example.org")
                .set("newTabUrl", "example.com"),
        );
        assert_eq!(
            home_page_target(&both).as_deref(),
            Some("https://example.org")
        );
    }

    #[test]
    fn the_home_page_refuses_unsafe_addresses_and_ignores_the_show_toggle() {
        for unsafe_address in [
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
            "mailto:a@b.c",
            "https://",
            "   ",
        ] {
            let unsafe_home = with(SettingsPatch::new().set("homePageUrl", unsafe_address));
            assert_eq!(home_page_target(&unsafe_home), None, "{unsafe_address}");
        }
        let shown = with(
            SettingsPatch::new()
                .set("showHomeButton", true)
                .set("homePageUrl", "example.org"),
        );
        let hidden = with(SettingsPatch::new().set("homePageUrl", "example.org"));
        assert_eq!(home_page_target(&shown), home_page_target(&hidden));
        assert!(shown.show_home_button);
        assert!(!hidden.show_home_button);
    }
}
