use ui::host_data::ImportSidebar;

use super::{BrowserDefinition, Family};

const fn named(
    id: &'static str,
    name: &'static str,
    bundle_ids: &'static [&'static str],
) -> BrowserDefinition {
    BrowserDefinition {
        id,
        name,
        family: Family::Chromium,
        bundle_ids,
        data_path: None,
        linux_path: None,
        linux_also: &[],
        keychain: None,
        root_is_profile: false,
        sidebar: ImportSidebar::None,
    }
}

macro_rules! chromium {
    ($id:literal, $name:literal, $bundles:expr, $data:literal key $key:literal linux $linux:literal) => {
        BrowserDefinition {
            linux_path: Some($linux),
            ..chromium!($id, $name, $bundles, $data key $key)
        }
    };
    ($id:literal, $name:literal, $bundles:expr, $data:literal key $key:literal) => {
        BrowserDefinition {
            data_path: Some($data),
            keychain: Some((concat!($key, " Safe Storage"), $key)),
            ..named($id, $name, &$bundles)
        }
    };
}

pub const BROWSERS: [BrowserDefinition; 28] = [
    chromium!("chrome", "Google Chrome", ["com.google.Chrome"], "Google/Chrome" key "Chrome" linux ".config/google-chrome"),
    BrowserDefinition {
        family: Family::Arc,
        sidebar: ImportSidebar::Arc,
        ..chromium!("arc", "Arc", ["company.thebrowser.Browser"], "Arc/User Data" key "Arc" linux ".config/arc")
    },
    chromium!("dia", "Dia", ["company.thebrowser.dia"], "Dia/User Data" key "Dia" linux ".config/dia"),
    BrowserDefinition {
        family: Family::Safari,
        ..named("safari", "Safari", &["com.apple.Safari"])
    },
    BrowserDefinition {
        family: Family::Firefox,
        data_path: Some("Firefox"),
        linux_path: Some(".mozilla/firefox"),
        linux_also: &[
            ".config/mozilla/firefox",
            ".var/app/org.mozilla.firefox/.mozilla/firefox",
            ".var/app/org.mozilla.firefox/config/mozilla/firefox",
            "snap/firefox/common/.mozilla/firefox",
        ],
        ..named("firefox", "Firefox", &["org.mozilla.firefox"])
    },
    BrowserDefinition {
        family: Family::Firefox,
        data_path: Some("zen"),
        linux_path: Some(".zen"),
        linux_also: &[
            ".config/zen",
            ".var/app/app.zen_browser.zen/.zen",
            ".var/app/app.zen_browser.zen/config/zen",
        ],
        sidebar: ImportSidebar::Zen,
        ..named("zen", "Zen", &["app.zen-browser.zen"])
    },
    chromium!("edge", "Microsoft Edge", ["com.microsoft.edgemac"], "Microsoft Edge" key "Microsoft Edge" linux ".config/microsoft-edge"),
    chromium!("edgeBeta", "Microsoft Edge Beta", ["com.microsoft.edgemac.Beta"], "Microsoft Edge Beta" key "Microsoft Edge" linux ".config/microsoft-edge-beta"),
    chromium!("edgeDev", "Microsoft Edge Dev", ["com.microsoft.edgemac.Dev"], "Microsoft Edge Dev" key "Microsoft Edge" linux ".config/microsoft-edge-dev"),
    chromium!("edgeCanary", "Microsoft Edge Canary", ["com.microsoft.edgemac.Canary"], "Microsoft Edge Canary" key "Microsoft Edge"),
    chromium!("brave", "Brave", ["com.brave.Browser"], "BraveSoftware/Brave-Browser" key "Brave" linux ".config/BraveSoftware/Brave-Browser"),
    chromium!("braveBeta", "Brave Beta", ["com.brave.Browser.beta"], "BraveSoftware/Brave-Browser-Beta" key "Brave" linux ".config/BraveSoftware/Brave-Browser-Beta"),
    chromium!("braveNightly", "Brave Nightly", ["com.brave.Browser.nightly"], "BraveSoftware/Brave-Browser-Nightly" key "Brave" linux ".config/BraveSoftware/Brave-Browser-Nightly"),
    chromium!("braveDev", "Brave Dev", ["com.brave.Browser.dev"], "BraveSoftware/Brave-Browser-Dev" key "Brave"),
    chromium!("braveOrigin", "Brave Origin", ["com.brave.Browser.origin"], "BraveSoftware/Brave-Origin" key "Brave"),
    chromium!("braveOriginBeta", "Brave Origin Beta", ["com.brave.Browser.origin.beta"], "BraveSoftware/Brave-Origin-Beta" key "Brave"),
    chromium!("braveOriginNightly", "Brave Origin Nightly", ["com.brave.Browser.origin.nightly"], "BraveSoftware/Brave-Origin-Nightly" key "Brave"),
    BrowserDefinition {
        keychain: Some(("Helium Storage Key", "Helium")),
        ..chromium!("helium", "Helium", ["net.imput.helium"], "net.imput.helium" key "Helium" linux ".config/net.imput.helium")
    },
    chromium!("aside", "Aside", ["at.studio.AsideBrowser"], "Aside" key "Aside"),
    BrowserDefinition {
        root_is_profile: true,
        linux_also: &[
            ".var/app/com.opera.Opera/config/opera",
            "snap/opera/current/.config/opera",
        ],
        ..chromium!("opera", "Opera", ["com.operasoftware.Opera"], "com.operasoftware.Opera" key "Opera" linux ".config/opera")
    },
    BrowserDefinition {
        root_is_profile: true,
        ..chromium!("operaGX", "Opera GX", ["com.operasoftware.OperaGX"], "com.operasoftware.OperaGX" key "Opera")
    },
    chromium!("vivaldi", "Vivaldi", ["com.vivaldi.Vivaldi"], "Vivaldi" key "Vivaldi" linux ".config/vivaldi"),
    chromium!("vivaldiSnapshot", "Vivaldi Snapshot", ["com.vivaldi.Vivaldi.snapshot"], "Vivaldi Snapshot" key "Vivaldi" linux ".config/vivaldi-snapshot"),
    chromium!("island", "Island", ["io.island.Island", "com.island.Island"], "Island" key "Island"),
    chromium!("chromeBeta", "Google Chrome Beta", ["com.google.Chrome.beta"], "Google/Chrome Beta" key "Chrome" linux ".config/google-chrome-beta"),
    chromium!("chromeDev", "Google Chrome Dev", ["com.google.Chrome.dev"], "Google/Chrome Dev" key "Chrome" linux ".config/google-chrome-unstable"),
    chromium!("chromeCanary", "Google Chrome Canary", ["com.google.Chrome.canary"], "Google/Chrome Canary" key "Chrome" linux ".config/google-chrome-canary"),
    chromium!("chromium", "Chromium", ["org.chromium.Chromium"], "Chromium" key "Chromium" linux ".config/chromium"),
];

pub fn windows_data_path(id: &str) -> Option<&'static str> {
    Some(match id {
        "chrome" => "Google/Chrome/User Data",
        "chromeBeta" => "Google/Chrome Beta/User Data",
        "chromeDev" => "Google/Chrome Dev/User Data",
        "chromeCanary" => "Google/Chrome SxS/User Data",
        "chromium" => "Chromium/User Data",
        "dia" => "Dia/User Data",
        "edge" => "Microsoft/Edge/User Data",
        "edgeBeta" => "Microsoft/Edge Beta/User Data",
        "edgeDev" => "Microsoft/Edge Dev/User Data",
        "edgeCanary" => "Microsoft/Edge SxS/User Data",
        "brave" => "BraveSoftware/Brave-Browser/User Data",
        "braveBeta" => "BraveSoftware/Brave-Browser-Beta/User Data",
        "braveNightly" => "BraveSoftware/Brave-Browser-Nightly/User Data",
        "braveOrigin" => "BraveSoftware/Brave-Origin/User Data",
        "braveOriginBeta" => "BraveSoftware/Brave-Origin-Beta/User Data",
        "braveOriginNightly" => "BraveSoftware/Brave-Origin-Nightly/User Data",
        "helium" => "imput/Helium/User Data",
        "aside" => "Aside/User Data",
        "vivaldi" => "Vivaldi/User Data",
        _ => return None,
    })
}

pub fn windows_roaming_path(id: &str) -> Option<&'static str> {
    Some(match id {
        "firefox" => "Mozilla/Firefox",
        "zen" => "zen",
        "opera" => "Opera Software/Opera Stable",
        "operaGX" => "Opera Software/Opera GX Stable",
        _ => return None,
    })
}
