use super::*;
use ardia_state::ids::{ProfileId, TabId, WindowId};
use ardia_state::tabs::Tab;

#[test]
fn clamp_zap_intensity_and_size_step_stay_within_bounds() {
    assert_eq!(clamp_zap_intensity(0), 1);
    assert_eq!(clamp_zap_intensity(1), 1);
    assert_eq!(clamp_zap_intensity(4), 4);
    assert_eq!(clamp_zap_intensity(9), 4);

    assert_eq!(step_size_pct(100, 5), 105);
    assert_eq!(step_size_pct(MIN_SIZE_PCT, -10), MIN_SIZE_PCT);
    assert_eq!(step_size_pct(MAX_SIZE_PCT, 20), MAX_SIZE_PCT);
}

#[test]
fn snippets_cover_css_and_js_tabs() {
    assert!(snippet_for(BoostCodeTab::Css, 0).is_some());
    assert!(snippet_for(BoostCodeTab::Css, 1).is_some());
    assert!(snippet_for(BoostCodeTab::Css, 2).is_none());
    assert!(snippet_for(BoostCodeTab::Js, 0).is_some());
    assert!(snippet_for(BoostCodeTab::Js, 1).is_some());
    assert!(snippet_for(BoostCodeTab::Js, 2).is_none());
}

#[test]
fn can_boost_tab_allows_only_http_https_non_incognito_tabs() {
    let default = ProfileId::default_profile();
    let incog = ProfileId::incognito(&WindowId::new("w1"), &default);
    let mut tab = Tab::new(
        TabId::new("t1"),
        WindowId::new("w1"),
        default,
        "https://meridian.press/essays",
        0,
    );
    assert!(can_boost_tab(&tab));

    tab.url = "ardia://settings".into();
    assert!(!can_boost_tab(&tab));

    tab.url = "chrome://extensions".into();
    assert!(!can_boost_tab(&tab));

    tab.url = "https://meridian.press/essays".into();
    tab.profile_id = incog;
    assert!(!can_boost_tab(&tab));
}
