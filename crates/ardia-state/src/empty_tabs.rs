use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::Millis;
use crate::tabs::{Tab, TabSnapshot};
use crate::windows::NewTabTarget;
use crate::{ProfileId, TabId, WindowId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum EmptyTab {
    #[default]
    Throwaway,
    Kept,
}

impl EmptyTab {
    pub fn is_throwaway(&self) -> bool {
        *self == EmptyTab::Throwaway
    }

    pub fn is_kept(self) -> bool {
        self == EmptyTab::Kept
    }

    pub fn at(self, url: &str) -> EmptyTab {
        if url.is_empty() {
            self
        } else {
            EmptyTab::Throwaway
        }
    }
}

pub fn throwaway(empty: &EmptyTab) -> bool {
    empty.is_throwaway()
}

impl Serialize for EmptyTab {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(self.is_kept())
    }
}

impl<'de> Deserialize<'de> for EmptyTab {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match crate::json::true_flag(deserializer)? {
            true => EmptyTab::Kept,
            false => EmptyTab::Throwaway,
        })
    }
}

impl Tab {
    pub fn kept_empty(&self) -> bool {
        self.empty.is_kept()
    }

    pub fn is_throwaway_empty(&self) -> bool {
        self.url.is_empty() && !self.kept_empty()
    }

    pub fn keep_empty(&mut self, empty: EmptyTab) {
        self.empty = empty.at(&self.url);
    }

    pub fn set_url(&mut self, url: String) {
        self.url = url;
        self.keep_empty(self.empty);
    }

    pub fn fill_address(&mut self, url: &str) {
        if self.url.is_empty() {
            self.url = url.to_owned();
        }
        self.empty = EmptyTab::Throwaway;
    }

    pub fn set_url_keeping(&mut self, url: String, empty: EmptyTab) {
        self.url = url;
        self.keep_empty(empty);
    }

    pub fn start_copy(
        &self,
        id: TabId,
        window_id: WindowId,
        profile_id: ProfileId,
        url: impl Into<String>,
        now: Millis,
    ) -> Tab {
        let mut copy = Tab::new(id, window_id, profile_id, url, now);
        copy.keep_empty(self.empty);
        copy
    }
}

impl TabSnapshot {
    pub fn is_throwaway_empty(&self) -> bool {
        self.url.is_empty() && !self.empty.is_kept()
    }
}

pub fn new_tab_bar_target(
    aimed: Option<NewTabTarget>,
    blank: Option<TabId>,
    active: Option<&Tab>,
) -> NewTabTarget {
    match (aimed, blank) {
        (Some(aimed), _) => aimed,
        (None, Some(tab)) if active.is_some_and(|t| t.pin.is_none() && !t.kept_empty()) => {
            NewTabTarget::Into(tab)
        }
        _ => NewTabTarget::List,
    }
}
