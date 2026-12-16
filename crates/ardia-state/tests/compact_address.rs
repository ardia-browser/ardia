use std::sync::Arc;

use ardia_state::BrowserState;
use ardia_state::ids::{ProfileId, WindowId};
use ardia_state::settings::TabAddressStyle;
use ardia_state::windows::{BrowserWindow, WindowKind};

fn with_windows(style: TabAddressStyle, minimalism: bool) -> BrowserState {
    let mut state = BrowserState::default();
    let settings = Arc::make_mut(&mut state.settings);
    settings.tab_address_style = style;
    settings.minimalism_mode = minimalism;
    let profile = ProfileId::from(ardia_state::ids::DEFAULT_PROFILE_ID);
    let windows = Arc::make_mut(&mut state.windows);
    for (id, kind) in [
        ("main", WindowKind::Main),
        ("little", WindowKind::LittleArdia),
    ] {
        windows.insert(
            WindowId::from(id),
            Arc::new(BrowserWindow::new(
                WindowId::from(id),
                kind,
                profile.clone(),
                0,
            )),
        );
    }
    state
}

#[test]
fn compact_address_applies_only_to_compact_windows_outside_minimalism_and_little_ardia() {
    let separate = with_windows(TabAddressStyle::Separate, false);
    assert!(!separate.compact_address_in("main"));

    let compact = with_windows(TabAddressStyle::Compact, false);
    assert!(compact.compact_address_in("main"));
    assert!(!compact.compact_address_in("little"));

    let minimal = with_windows(TabAddressStyle::Compact, true);
    assert!(!minimal.compact_address_in("main"));
}

#[test]
fn url_host_keeps_only_the_host_without_scheme_www_or_path() {
    use ardia_state::tabs::url_host;
    assert_eq!(url_host("https://www.example.com/a/b?q=1#x"), "example.com");
    assert_eq!(url_host("http://news.site.org/"), "news.site.org");
    assert_eq!(url_host("example.net/path"), "example.net");
    assert_eq!(url_host(""), "");
}
