use ardia_browsing_core::features::{self, FeatureArea, FeatureSpec, MobileSupport, Platform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MobilePlatform {
    Ios,
    Android,
}

impl From<MobilePlatform> for Platform {
    fn from(platform: MobilePlatform) -> Self {
        match platform {
            MobilePlatform::Ios => Self::Ios,
            MobilePlatform::Android => Self::Android,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MobileFeatureSupport {
    Automatic,
    Adapted,
    DesktopOnly,
}

impl From<MobileSupport> for MobileFeatureSupport {
    fn from(support: MobileSupport) -> Self {
        match support {
            MobileSupport::Automatic => Self::Automatic,
            MobileSupport::Adapted => Self::Adapted,
            MobileSupport::DesktopOnly => Self::DesktopOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MobileFeatureArea {
    Browsing,
    Appearance,
    Privacy,
    Omnibox,
    Sync,
    PageActions,
    Plugins,
    WindowChrome,
}

impl From<FeatureArea> for MobileFeatureArea {
    fn from(area: FeatureArea) -> Self {
        match area {
            FeatureArea::Browsing => Self::Browsing,
            FeatureArea::Appearance => Self::Appearance,
            FeatureArea::Privacy => Self::Privacy,
            FeatureArea::Omnibox => Self::Omnibox,
            FeatureArea::Sync => Self::Sync,
            FeatureArea::PageActions => Self::PageActions,
            FeatureArea::Plugins => Self::Plugins,
            FeatureArea::WindowChrome => Self::WindowChrome,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileFeatureInfo {
    pub id: String,
    pub title: String,
    pub area: MobileFeatureArea,
    pub support: MobileFeatureSupport,
    pub setting_key: Option<String>,
}

impl From<&FeatureSpec> for MobileFeatureInfo {
    fn from(spec: &FeatureSpec) -> Self {
        Self {
            id: spec.id.to_owned(),
            title: spec.title.to_owned(),
            area: spec.area.into(),
            support: spec.mobile_support.into(),
            setting_key: spec.setting_key.map(str::to_owned),
        }
    }
}

#[uniffi::export]
#[must_use]
pub fn mobile_features_for(platform: MobilePlatform) -> Vec<MobileFeatureInfo> {
    features::features_for_platform(platform.into())
        .into_iter()
        .map(MobileFeatureInfo::from)
        .collect()
}

#[uniffi::export]
#[must_use]
pub fn is_mobile_feature_available(id: String, platform: MobilePlatform) -> bool {
    features::is_feature_available(&id, platform.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_mobile_features_exclude_desktop_only() {
        for platform in [MobilePlatform::Ios, MobilePlatform::Android] {
            let list = mobile_features_for(platform);
            assert_ne!(list.len(), 0);
            assert!(
                list.iter()
                    .all(|item| item.support != MobileFeatureSupport::DesktopOnly)
            );
            assert!(is_mobile_feature_available(
                "adaptive_dark".to_owned(),
                platform
            ));
            assert!(!is_mobile_feature_available(
                "multi_window".to_owned(),
                platform
            ));
        }
    }
}
