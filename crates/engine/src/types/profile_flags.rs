use serde::{Deserialize, Serialize};

use super::ProfileInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileFlag {
    PasswordsOffered,
    AddressesAutofilled,
    CardsAutofilled,
    PreloadPages,
    HttpsOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageLoads {
    pub preload_pages: bool,
    pub https_only: bool,
}

impl ProfileInfo {
    pub fn set_flag(&mut self, flag: ProfileFlag, on: bool) {
        let kept = match flag {
            ProfileFlag::PasswordsOffered => &mut self.passwords_offered,
            ProfileFlag::AddressesAutofilled => &mut self.addresses_autofilled,
            ProfileFlag::CardsAutofilled => &mut self.cards_autofilled,
            ProfileFlag::PreloadPages => &mut self.page_loads.preload_pages,
            ProfileFlag::HttpsOnly => &mut self.page_loads.https_only,
        };
        *kept = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engine_without_the_https_only_flag_reads_as_off() {
        let mut info: ProfileInfo =
            serde_json::from_str(r#"{"name": "Default", "preloadPages": true}"#).unwrap();
        assert!(info.page_loads.preload_pages);
        assert!(!info.page_loads.https_only);
        info.set_flag(ProfileFlag::HttpsOnly, true);
        let wire = serde_json::to_value(&info).unwrap();
        assert_eq!(wire["httpsOnly"], true);
        assert_eq!(wire["preloadPages"], true);
        assert_eq!(serde_json::from_value::<ProfileInfo>(wire).unwrap(), info);
    }
}
