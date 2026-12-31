use super::{APP_SCHEME, strip_prefix_ci, to_engine_url};

const REGULAR_ONLY_PAGES: [&str; 4] = ["settings", "help", "extensions", "password-manager"];

pub fn is_regular_only_page(url: &str) -> bool {
    let address = to_engine_url(url.trim());
    let address = strip_prefix_ci(&address, "view-source:").unwrap_or(&address);
    [APP_SCHEME, "chrome"]
        .iter()
        .find_map(|scheme| strip_prefix_ci(address, scheme)?.strip_prefix(':'))
        .and_then(|rest| url::Url::parse(&format!("https:{rest}")).ok())
        .and_then(|parsed| parsed.host_str().map(|h| REGULAR_ONLY_PAGES.contains(&h)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_kept_out_of_incognito_are_known_in_every_spelling() {
        for url in [
            "chrome://settings",
            "chrome://settings/cookies?search=a#b",
            "CHROME://Settings/",
            " chrome://settings/ ",
            "chrome:settings",
            "chrome:/settings",
            "chrome:///settings",
            "chrome://settings:1/",
            "chrome://x@settings/",
            "chrome://%73ettings/",
            "ardia://help",
            "ardia:/extensions",
            "about:settings",
            "view-source:chrome://password-manager/",
            "View-Source:chrome:/extensions",
        ] {
            assert!(is_regular_only_page(url), "{url}");
        }
        for url in [
            "",
            "chrome://",
            "chrome://history/",
            "chrome://version/settings",
            "chrome://settings.example/",
            "about:blank",
            "https://settings/",
            "https://a.example/?u=chrome://settings/",
            "settings",
        ] {
            assert!(!is_regular_only_page(url), "{url}");
        }
    }
}
