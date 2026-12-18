use super::Tab;
use crate::omnibox::url::host_of;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinnedFavicon {
    pub host: String,
    pub icon: Option<String>,
}

impl Tab {
    pub fn pin_key(&self) -> &str {
        self.pin_key.as_deref().unwrap_or(self.id.as_str())
    }

    pub fn pin_home(&self) -> &str {
        self.pinned_url
            .as_deref()
            .filter(|u| !u.is_empty())
            .unwrap_or(&self.url)
    }

    pub(crate) fn fallback_pinned_favicon(
        &self,
        copies: &[Arc<Tab>],
    ) -> Option<Arc<PinnedFavicon>> {
        if self.pinned_favicon.is_some() || !crate::pin_share::is_top_app(self) {
            return None;
        }
        let host = host_of(self.pinned_url.as_deref()?);
        copies
            .iter()
            .filter(|copy| crate::pin_share::is_top_app(copy))
            .filter_map(|copy| copy.pinned_favicon.as_ref())
            .find(|icon| !host.is_empty() && icon.host == host)
            .cloned()
    }

    pub(crate) fn remember_pinned_favicon(&mut self) {
        if !crate::pin_share::is_top_app(self) {
            return;
        }
        let icon = self
            .favicon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if icon.is_none() && !self.favicon_cleared() {
            return;
        };
        let host = host_of(self.pinned_url.as_deref().unwrap_or_default());
        if !host.is_empty() && host == host_of(&self.url) {
            self.pinned_favicon = Some(Arc::new(PinnedFavicon {
                host,
                icon: icon.map(str::to_owned),
            }));
        }
    }
}
