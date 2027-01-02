const LOCAL_ONLY_KEYS: [&str; 23] = [
    "cliControl",
    "cliPrivateWindows",
    "allowJavaScriptFromAppleEvents",
    "extensionSearchEngines",
    "defaultProfileId",
    "customSearchUrl",
    "newTabUrl",
    "customSearchEngines",
    "customSiteSearches",
    "engineMode",
    "pageEngine",
    "websiteEngines",
    "protectedVideoInWebKit",
    "offerWebKitForProtectedVideo",
    "engineSwitchKeepsPage",
    "engineSwitchAsksAboutUnsavedWork",
    "engineSwitchCarriesSiteData",
    "showCliPill",
    "webKitFraudWarnings",
    "historyFullTextEnabled",
    "historyFullTextRetentionDays",
    "historyFullTextAllowRules",
    "historyFullTextBlockRules",
];

const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

pub(super) const fn in_config_file(key: &str) -> bool {
    let mut i = 0;
    while i < LOCAL_ONLY_KEYS.len() {
        if same_text(LOCAL_ONLY_KEYS[i], key) {
            return false;
        }
        i += 1;
    }
    true
}
