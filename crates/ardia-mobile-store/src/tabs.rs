use std::collections::HashSet;

pub const POSITION_STEP: f64 = 1024.0;
pub const UNDO_LIMIT: usize = 20;
pub const RECENT_TABS_LIMIT: usize = 8;
pub const ARCHIVE_CARD_THRESHOLD: usize = 8;
pub const ARCHIVE_RETENTION_MS: i64 = 90 * 24 * HOUR_MS;
pub const ARCHIVE_LIMIT: usize = 2000;
pub const MOST_MOVED_TABS: usize = 2000;
pub const MOST_SPACES: usize = 256;
const HOUR_MS: i64 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TabOrigin {
    Typed,
    Search,
    Link,
    Sync,
    Share,
    Sent,
}

impl TabOrigin {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Typed => "typed",
            Self::Search => "search",
            Self::Link => "link",
            Self::Sync => "sync",
            Self::Share => "share",
            Self::Sent => "sent",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "search" => Self::Search,
            "link" => Self::Link,
            "sync" => Self::Sync,
            "share" => Self::Share,
            "sent" => Self::Sent,
            _ => Self::Typed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AutoArchiveInterval {
    OneHour,
    FourHours,
    TwelveHours,
    Day,
    ThreeDays,
    Week,
    Never,
}

impl AutoArchiveInterval {
    pub const ALL: [Self; 7] = [
        Self::OneHour,
        Self::FourHours,
        Self::TwelveHours,
        Self::Day,
        Self::ThreeDays,
        Self::Week,
        Self::Never,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::OneHour => "oneHour",
            Self::FourHours => "fourHours",
            Self::TwelveHours => "twelveHours",
            Self::Day => "day",
            Self::ThreeDays => "threeDays",
            Self::Week => "week",
            Self::Never => "never",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|interval| interval.key() == key)
    }

    #[must_use]
    pub const fn duration_ms(self) -> Option<i64> {
        match self {
            Self::OneHour => Some(HOUR_MS),
            Self::FourHours => Some(4 * HOUR_MS),
            Self::TwelveHours => Some(12 * HOUR_MS),
            Self::Day => Some(24 * HOUR_MS),
            Self::ThreeDays => Some(72 * HOUR_MS),
            Self::Week => Some(168 * HOUR_MS),
            Self::Never => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub url: String,
    pub title: String,
    pub created_ms: i64,
    pub last_active_ms: i64,
    pub archived_at_ms: Option<i64>,
    pub position: f64,
    pub space_id: Option<String>,
    pub favicon_url: Option<String>,
    pub theme_color: Option<String>,
    pub snapshot_file: Option<String>,
    pub origin: TabOrigin,
    pub received_key: Option<String>,
    pub received_from_device: Option<String>,
    pub pinned_key: Option<String>,
    pub is_private: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabPatch {
    pub url: Option<String>,
    pub title: Option<String>,
    pub favicon_url: Option<String>,
    pub theme_color: Option<String>,
    pub snapshot_file: Option<String>,
    pub pinned_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TabSpaces {
    pub current: Option<String>,
    pub default_id: Option<String>,
    pub known: Vec<String>,
}

impl TabSpaces {
    #[must_use]
    pub fn is_split(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| self.known.contains(current))
    }

    #[must_use]
    pub fn space_of<'a>(&'a self, space_id: Option<&'a String>) -> Option<&'a String> {
        match space_id {
            Some(id) if self.known.contains(id) => Some(id),
            _ => self.default_id.as_ref(),
        }
    }

    #[must_use]
    pub fn belongs(&self, space_id: Option<&String>) -> bool {
        !self.is_split() || self.space_of(space_id) == self.current.as_ref()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClosedTab {
    pub tab: Tab,
    pub was_selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabsData {
    pub open: Vec<Tab>,
    pub privates: Vec<Tab>,
    pub selected_id: Option<String>,
    pub undo: Vec<Vec<ClosedTab>>,
    pub archive: Option<Vec<Tab>>,
    pub archived_count: u64,
    pub spaces: TabSpaces,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    pub put: Vec<Tab>,
    pub remove: Vec<String>,
    pub ended_pages: Vec<String>,
    pub clear_archived: bool,
}

impl Delta {
    fn put(&mut self, tab: &Tab) {
        if tab.is_private {
            return;
        }
        if let Some(existing) = self.put.iter_mut().find(|t| t.id == tab.id) {
            existing.clone_from(tab);
        } else {
            self.put.push(tab.clone());
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.put.is_empty()
            && self.remove.is_empty()
            && self.ended_pages.is_empty()
            && !self.clear_archived
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Received {
    pub key: String,
    pub from_device: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRequest {
    pub url: String,
    pub title: Option<String>,
    pub origin: TabOrigin,
    pub is_private: bool,
    pub after: Option<String>,
    pub selecting: bool,
    pub space_id: Option<String>,
    pub received: Option<Received>,
    pub pinned_key: Option<String>,
}

impl OpenRequest {
    #[must_use]
    pub fn new(url: impl Into<String>, origin: TabOrigin) -> Self {
        Self {
            url: url.into(),
            title: None,
            origin,
            is_private: false,
            after: None,
            selecting: true,
            space_id: None,
            received: None,
            pinned_key: None,
        }
    }
}

#[must_use]
pub fn is_auto_archive_due(
    last_active_ms: i64,
    now: i64,
    interval: AutoArchiveInterval,
    viewed: bool,
) -> bool {
    match interval.duration_ms() {
        None => false,
        Some(_) if viewed || last_active_ms > now => false,
        Some(duration) => now.saturating_sub(last_active_ms) >= duration,
    }
}

#[must_use]
pub fn is_syncable_url(url: &str) -> bool {
    let lower = url.get(..8).map_or_default(str::to_ascii_lowercase);
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[must_use]
pub fn position_between(lower: Option<f64>, upper: Option<f64>) -> Option<f64> {
    match (lower, upper) {
        (None, None) => Some(0.0),
        (Some(lower), None) => Some(lower + POSITION_STEP),
        (None, Some(upper)) => Some(upper - POSITION_STEP),
        (Some(lower), Some(upper)) => {
            let middle = f64::midpoint(lower, upper);
            (middle > lower && middle < upper && upper - lower > 1e-6).then_some(middle)
        }
    }
}

fn by_position(a: &Tab, b: &Tab) -> std::cmp::Ordering {
    a.position.total_cmp(&b.position)
}

#[must_use]
pub fn recency_order(tabs: &[&Tab], selected_id: Option<&str>) -> Vec<Tab> {
    let mut sorted: Vec<Tab> = tabs.iter().map(|t| (*t).clone()).collect();
    sorted.sort_by(|lhs, rhs| {
        if lhs.id == rhs.id {
            return std::cmp::Ordering::Equal;
        }
        if Some(lhs.id.as_str()) == selected_id {
            return std::cmp::Ordering::Greater;
        }
        if Some(rhs.id.as_str()) == selected_id {
            return std::cmp::Ordering::Less;
        }
        lhs.last_active_ms
            .cmp(&rhs.last_active_ms)
            .then_with(|| by_position(lhs, rhs))
    });
    sorted
}

fn most_recent<'a>(tabs: impl Iterator<Item = &'a Tab>) -> Option<&'a Tab> {
    tabs.fold(None, |best: Option<&Tab>, tab| match best {
        Some(best) if tab.last_active_ms <= best.last_active_ms => Some(best),
        _ => Some(tab),
    })
}

fn insert_sorted(list: &mut Vec<Tab>, tab: Tab) {
    list.retain(|t| t.id != tab.id);
    let index = list
        .iter()
        .position(|t| t.position > tab.position)
        .unwrap_or(list.len());
    list.insert(index, tab);
}

fn renumber(list: &mut [Tab]) {
    let mut position = 0.0;
    for tab in list {
        tab.position = position;
        position += POSITION_STEP;
    }
}

fn end_position(list: &[Tab]) -> f64 {
    list.last()
        .map_or(0.0, |last| last.position + POSITION_STEP)
}

impl TabsData {
    #[must_use]
    pub fn launch(mut open: Vec<Tab>, archived_count: u64) -> Self {
        open.sort_by(by_position);
        let selected_id = most_recent(open.iter()).map(|t| t.id.clone());
        Self {
            open,
            selected_id,
            archived_count,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<&Tab> {
        self.open
            .iter()
            .chain(self.privates.iter())
            .chain(self.archive.iter().flatten())
            .find(|t| t.id == id)
    }

    #[must_use]
    pub fn selected(&self) -> Option<&Tab> {
        let id = self.selected_id.as_deref()?;
        self.open
            .iter()
            .chain(self.privates.iter())
            .find(|t| t.id == id)
    }

    #[must_use]
    pub fn is_private_tab(&self, id: &str) -> bool {
        self.privates.iter().any(|t| t.id == id)
    }

    pub fn space_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.open
            .iter()
            .filter(|t| self.spaces.belongs(t.space_id.as_ref()))
    }

    #[must_use]
    pub fn deck_order(&self) -> Vec<Tab> {
        let all: Vec<&Tab> = self.space_tabs().chain(self.privates.iter()).collect();
        recency_order(&all, self.selected_id.as_deref())
    }

    #[must_use]
    pub fn tab_before(&self, id: &str) -> Option<Tab> {
        let closing_private = self.find(id).is_some_and(|t| t.is_private);
        let others: Vec<Tab> = self
            .deck_order()
            .into_iter()
            .filter(|t| t.id != id)
            .collect();
        others
            .iter()
            .rev()
            .find(|t| t.is_private == closing_private)
            .or_else(|| others.last())
            .cloned()
    }

    fn reselect_for_space(&mut self) {
        let shown_has = |id: &str| self.space_tabs().any(|t| t.id == id);
        if let Some(selected) = self.selected_id.as_deref()
            && (self.is_private_tab(selected) || shown_has(selected))
        {
            return;
        }
        self.selected_id = most_recent(self.space_tabs()).map(|t| t.id.clone());
    }

    pub fn set_spaces(&mut self, spaces: TabSpaces) -> bool {
        if self.spaces == spaces {
            return false;
        }
        self.spaces = spaces;
        self.reselect_for_space();
        true
    }

    fn touch(&mut self, id: &str, now: i64, delta: &mut Delta) {
        if let Some(tab) = self.open.iter_mut().find(|t| t.id == id) {
            tab.last_active_ms = now;
            let copy = tab.clone();
            delta.put(&copy);
        } else if let Some(tab) = self.privates.iter_mut().find(|t| t.id == id) {
            tab.last_active_ms = now;
        }
    }

    pub fn select(&mut self, id: Option<&str>, now: i64, delta: &mut Delta) {
        if let Some(current) = self.selected().map(|t| t.id.clone())
            && Some(current.as_str()) != id
        {
            self.touch(&current, now.saturating_sub(1), delta);
        }
        self.selected_id = id.map(str::to_owned);
        if let Some(id) = id {
            self.touch(id, now, delta);
        }
    }

    pub fn move_to_space(&mut self, id: &str, space: Option<String>, delta: &mut Delta) {
        let Some(tab) = self.open.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if tab.space_id == space {
            return;
        }
        tab.space_id = space;
        let copy = tab.clone();
        delta.put(&copy);
        self.reselect_for_space();
    }

    pub fn move_tabs_to_space(
        &mut self,
        ids: &[String],
        space: Option<&String>,
        delta: &mut Delta,
    ) {
        let mut moved = false;
        for tab in &mut self.open {
            if tab.space_id.as_ref() != space && ids.contains(&tab.id) {
                tab.space_id = space.cloned();
                delta.put(tab);
                moved = true;
            }
        }
        if moved {
            self.reselect_for_space();
        }
    }

    #[must_use]
    pub fn recently_closed(&self, limit: usize) -> Vec<Tab> {
        let mut seen = HashSet::new();
        self.undo
            .iter()
            .rev()
            .flat_map(|group| group.iter())
            .filter(|closed| !self.open.iter().any(|t| t.id == closed.tab.id))
            .filter(|closed| seen.insert(closed.tab.id.clone()))
            .take(limit)
            .map(|closed| {
                self.archive
                    .iter()
                    .flatten()
                    .find(|t| t.id == closed.tab.id)
                    .cloned()
                    .unwrap_or_else(|| closed.tab.clone())
            })
            .collect()
    }

    pub fn move_tab(&mut self, id: &str, before: Option<&str>, delta: &mut Delta) {
        let privately = self.is_private_tab(id);
        let list = if privately {
            &self.privates
        } else {
            &self.open
        };
        let Some(tab) = list.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        if before == Some(id) {
            return;
        }
        let mut shown_now: Vec<Tab> = if privately {
            self.privates.clone()
        } else {
            self.space_tabs().cloned().collect()
        };
        shown_now.sort_by(by_position);
        let shown: Vec<&Tab> = shown_now.iter().filter(|t| t.id != id).collect();
        let at = match before {
            None => Some(shown.len()),
            Some(before) => shown.iter().position(|t| t.id == before),
        };
        let Some(at) = at else {
            return;
        };
        if shown_now.get(at).is_some_and(|t| t.id == id) {
            return;
        }
        let lower = at
            .checked_sub(1)
            .and_then(|i| shown.get(i))
            .copied()
            .cloned();
        let upper = shown.get(at).copied().cloned();
        let between = position_between(
            lower.as_ref().map(|t| t.position),
            upper.as_ref().map(|t| t.position),
        );
        let list = if privately {
            &mut self.privates
        } else {
            &mut self.open
        };
        if let Some(position) = between {
            let mut moved = tab;
            moved.position = position;
            delta.put(&moved);
            insert_sorted(list, moved);
            return;
        }
        let mut rest: Vec<Tab> = list.iter().filter(|t| t.id != id).cloned().collect();
        rest.sort_by(by_position);
        let anchor = match (&upper, &lower) {
            (Some(upper), _) => rest
                .iter()
                .position(|t| t.id == upper.id)
                .unwrap_or(rest.len()),
            (None, Some(lower)) => rest
                .iter()
                .position(|t| t.id == lower.id)
                .map_or(rest.len(), |i| i.saturating_add(1)),
            (None, None) => rest.len(),
        };
        rest.insert(anchor.min(rest.len()), tab);
        renumber(&mut rest);
        for t in &rest {
            delta.put(t);
        }
        *list = rest;
    }

    fn place_after(list: &mut [Tab], after: Option<&str>, delta: &mut Delta) -> f64 {
        let end = end_position(list);
        let Some(index) = after.and_then(|after| list.iter().position(|t| t.id == after)) else {
            return end;
        };
        let here = list.get(index).map(|t| t.position);
        let next = list.get(index.saturating_add(1)).map(|t| t.position);
        if let Some(between) = position_between(here, next) {
            return between;
        }
        renumber(list);
        for tab in list.iter() {
            delta.put(tab);
        }
        list.get(index)
            .map_or(end, |t| t.position + POSITION_STEP / 2.0)
    }

    pub fn open_tab(
        &mut self,
        request: &OpenRequest,
        now: i64,
        id: String,
        delta: &mut Delta,
    ) -> Tab {
        let opener = request
            .after
            .as_deref()
            .and_then(|after| self.find(after))
            .cloned();
        let after_private = request
            .after
            .as_deref()
            .is_some_and(|after| self.is_private_tab(after));
        let space_id = match &opener {
            Some(opener) if !opener.is_private => opener.space_id.clone(),
            _ => request.space_id.clone(),
        };
        let mut tab = Tab {
            id,
            url: request.url.clone(),
            title: request.title.clone().unwrap_or_default(),
            created_ms: now,
            last_active_ms: now,
            archived_at_ms: None,
            position: 0.0,
            space_id,
            favicon_url: None,
            theme_color: None,
            snapshot_file: None,
            origin: request.origin,
            received_key: request.received.as_ref().map(|r| r.key.clone()),
            received_from_device: request
                .received
                .as_ref()
                .and_then(|r| r.from_device.clone()),
            pinned_key: request.pinned_key.clone(),
            is_private: false,
        };
        let after = request.after.as_deref();
        if request.is_private || after_private {
            tab.is_private = true;
            tab.space_id = None;
            tab.pinned_key = None;
            tab.received_key = None;
            tab.received_from_device = None;
            let mut scratch = Delta::default();
            tab.position = Self::place_after(&mut self.privates, after, &mut scratch);
            insert_sorted(&mut self.privates, tab.clone());
        } else {
            tab.position = Self::place_after(&mut self.open, after, delta);
            insert_sorted(&mut self.open, tab.clone());
            delta.put(&tab);
        }
        if request.selecting {
            self.select(Some(&tab.id), now, delta);
        }
        self.find(&tab.id).cloned().unwrap_or(tab)
    }

    pub fn archive_tabs(&mut self, ids: &[String], undoable: bool, now: i64, delta: &mut Delta) {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let closing: Vec<Tab> = self
            .open
            .iter()
            .filter(|t| set.contains(t.id.as_str()))
            .cloned()
            .collect();
        if closing.is_empty() {
            return;
        }
        if undoable {
            let selected = self.selected_id.clone();
            self.undo.push(
                closing
                    .iter()
                    .map(|tab| ClosedTab {
                        tab: tab.clone(),
                        was_selected: Some(&tab.id) == selected.as_ref(),
                    })
                    .collect(),
            );
            let overflow = self.undo.len().saturating_sub(UNDO_LIMIT);
            self.undo.drain(..overflow);
        }
        let shown: Vec<String> = self.space_tabs().map(|t| t.id.clone()).collect();
        let selected_index = self
            .selected_id
            .as_ref()
            .and_then(|selected| shown.iter().position(|id| id == selected));
        self.open.retain(|t| !set.contains(t.id.as_str()));
        let remaining: Vec<String> = shown
            .into_iter()
            .filter(|id| !set.contains(id.as_str()))
            .collect();
        let archived: Vec<Tab> = closing
            .iter()
            .map(|tab| Tab {
                archived_at_ms: Some(now),
                ..tab.clone()
            })
            .collect();
        for tab in &archived {
            delta.put(tab);
        }
        if let Some(archive) = &mut self.archive {
            let mut merged = archived.clone();
            merged.append(archive);
            merged.sort_by(|a, b| {
                b.archived_at_ms
                    .unwrap_or(0)
                    .cmp(&a.archived_at_ms.unwrap_or(0))
            });
            *archive = merged;
        }
        self.archived_count = self
            .archived_count
            .saturating_add(u64::try_from(archived.len()).unwrap_or(u64::MAX));
        if self.selected_id.as_deref().is_some_and(|s| set.contains(s)) {
            let neighbour = selected_index.and_then(|index| {
                let last = remaining.len().checked_sub(1)?;
                remaining.get(index.min(last)).cloned()
            });
            self.selected_id.clone_from(&neighbour);
            if let Some(neighbour) = neighbour {
                self.touch(&neighbour, now, delta);
            }
        }
        delta.ended_pages.extend(closing.into_iter().map(|t| t.id));
    }

    pub fn close_private_tabs(&mut self, ids: &[String], delta: &mut Delta) {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if !self.privates.iter().any(|t| set.contains(t.id.as_str())) {
            return;
        }
        let selected_index = self
            .selected_id
            .as_ref()
            .and_then(|selected| self.privates.iter().position(|t| &t.id == selected));
        let ended: Vec<String> = self
            .privates
            .iter()
            .filter(|t| set.contains(t.id.as_str()))
            .map(|t| t.id.clone())
            .collect();
        self.privates.retain(|t| !set.contains(t.id.as_str()));
        if self.selected_id.as_deref().is_some_and(|s| set.contains(s)) {
            self.selected_id = match selected_index {
                Some(index) if !self.privates.is_empty() => self
                    .privates
                    .get(index.min(self.privates.len().saturating_sub(1)))
                    .map(|t| t.id.clone()),
                _ => most_recent(self.space_tabs()).map(|t| t.id.clone()),
            };
        }
        delta.ended_pages.extend(ended);
    }

    pub fn close_tab(&mut self, id: &str, now: i64, delta: &mut Delta) {
        let ids = [id.to_owned()];
        if self.is_private_tab(id) {
            self.close_private_tabs(&ids, delta);
        } else {
            self.archive_tabs(&ids, true, now, delta);
        }
    }

    pub fn close_all_private(&mut self, delta: &mut Delta) {
        let ids: Vec<String> = self.privates.iter().map(|t| t.id.clone()).collect();
        self.close_private_tabs(&ids, delta);
    }

    pub fn close_all(&mut self, now: i64, delta: &mut Delta) {
        self.close_all_private(delta);
        let ids: Vec<String> = self.space_tabs().map(|t| t.id.clone()).collect();
        self.archive_tabs(&ids, true, now, delta);
    }

    pub fn forget_all(&mut self, delta: &mut Delta) {
        delta.remove.extend(self.open.iter().map(|t| t.id.clone()));
        delta.ended_pages.extend(
            self.privates
                .iter()
                .chain(self.open.iter())
                .map(|t| t.id.clone()),
        );
        delta.clear_archived = true;
        self.open.clear();
        self.privates.clear();
        self.selected_id = None;
        self.undo.clear();
        if let Some(archive) = &mut self.archive {
            archive.clear();
        }
        self.archived_count = 0;
    }

    fn unarchive(&mut self, restored_id: &str) {
        let known = match &mut self.archive {
            Some(archive) => {
                let before = archive.len();
                archive.retain(|t| t.id != restored_id);
                before.saturating_sub(archive.len())
            }
            None => 1,
        };
        self.archived_count = self
            .archived_count
            .saturating_sub(u64::try_from(known.max(1)).unwrap_or(u64::MAX));
    }

    pub fn reopen_last_closed(&mut self, now: i64, delta: &mut Delta) -> Vec<String> {
        let Some(group) = self.undo.pop() else {
            return Vec::new();
        };
        let several = group.len() > 1;
        let mut reopened = Vec::new();
        let mut selection = None;
        for closed in group {
            if self.open.iter().any(|t| t.id == closed.tab.id) {
                continue;
            }
            let current = self
                .archive
                .iter()
                .flatten()
                .find(|t| t.id == closed.tab.id)
                .cloned()
                .unwrap_or_else(|| closed.tab.clone());
            let clash = self
                .open
                .iter()
                .any(|t| t.position.total_cmp(&closed.tab.position).is_eq());
            let end = end_position(&self.open);
            let tab = Tab {
                archived_at_ms: None,
                last_active_ms: if several {
                    closed.tab.last_active_ms
                } else {
                    now
                },
                position: if clash { end } else { closed.tab.position },
                ..current
            };
            self.unarchive(&tab.id);
            delta.put(&tab);
            reopened.push(tab.id.clone());
            if closed.was_selected {
                selection = Some(tab.id.clone());
            }
            insert_sorted(&mut self.open, tab);
        }
        if let Some(target) = selection.or_else(|| reopened.last().cloned()) {
            self.select(Some(&target), now, delta);
        }
        reopened
    }

    pub fn restore_archived(&mut self, archived: Tab, now: i64, delta: &mut Delta) -> bool {
        if archived.archived_at_ms.is_none() || self.open.iter().any(|t| t.id == archived.id) {
            return false;
        }
        let tab = Tab {
            archived_at_ms: None,
            position: end_position(&self.open),
            last_active_ms: now,
            is_private: false,
            ..archived
        };
        self.unarchive(&tab.id);
        for group in &mut self.undo {
            group.retain(|closed| closed.tab.id != tab.id);
        }
        self.undo.retain(|group| !group.is_empty());
        delta.put(&tab);
        let id = tab.id.clone();
        insert_sorted(&mut self.open, tab);
        self.select(Some(&id), now, delta);
        true
    }

    pub fn update(&mut self, id: &str, patch: &TabPatch, delta: &mut Delta) -> bool {
        let Some(current) = self.find(id).cloned() else {
            return false;
        };
        let mut next = current.clone();
        let set = |field: &mut String, value: &Option<String>| {
            if let Some(value) = value
                && field != value
            {
                field.clone_from(value);
            }
        };
        set(&mut next.url, &patch.url);
        set(&mut next.title, &patch.title);
        let set_optional = |field: &mut Option<String>, value: &Option<String>| {
            if value.is_some() && field != value {
                field.clone_from(value);
            }
        };
        set_optional(&mut next.favicon_url, &patch.favicon_url);
        set_optional(&mut next.theme_color, &patch.theme_color);
        set_optional(&mut next.snapshot_file, &patch.snapshot_file);
        if !next.is_private {
            set_optional(&mut next.pinned_key, &patch.pinned_key);
        }
        if next == current {
            return false;
        }
        for list in [&mut self.open, &mut self.privates] {
            if let Some(slot) = list.iter_mut().find(|t| t.id == id) {
                slot.clone_from(&next);
            }
        }
        if let Some(slot) = self.archive.iter_mut().flatten().find(|t| t.id == id) {
            slot.clone_from(&next);
        }
        delta.put(&next);
        true
    }

    pub fn run_auto_archive(&mut self, interval: AutoArchiveInterval, now: i64, delta: &mut Delta) {
        let selected = self.selected_id.clone();
        let due: Vec<String> = self
            .open
            .iter()
            .filter(|t| {
                is_auto_archive_due(
                    t.last_active_ms,
                    now,
                    interval,
                    Some(&t.id) == selected.as_ref(),
                )
            })
            .map(|t| t.id.clone())
            .collect();
        if !due.is_empty() {
            self.archive_tabs(&due, false, now, delta);
        }
    }

    pub fn with_archive(&mut self, rows: Vec<Tab>) {
        let open: HashSet<String> = self
            .open
            .iter()
            .chain(self.privates.iter())
            .map(|t| t.id.clone())
            .collect();
        let mut merged: Vec<Tab> = Vec::new();
        let mut seen = HashSet::new();
        for tab in self.archive.take().into_iter().flatten().chain(rows) {
            if tab.archived_at_ms.is_some()
                && !open.contains(&tab.id)
                && seen.insert(tab.id.clone())
            {
                merged.push(tab);
            }
        }
        merged.sort_by(|a, b| {
            b.archived_at_ms
                .unwrap_or(0)
                .cmp(&a.archived_at_ms.unwrap_or(0))
        });
        self.archive = Some(merged);
    }

    pub fn delete_archived(&mut self, ids: &[String], delta: &mut Delta) {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if set.is_empty() {
            return;
        }
        let open: HashSet<&str> = self.open.iter().map(|t| t.id.as_str()).collect();
        let targets: Vec<String> = set
            .iter()
            .filter(|id| !open.contains(*id))
            .map(|id| (*id).to_owned())
            .collect();
        let removed = match &mut self.archive {
            Some(archive) => {
                let before = archive.len();
                archive.retain(|t| !set.contains(t.id.as_str()));
                before.saturating_sub(archive.len())
            }
            None => targets.len(),
        };
        for group in &mut self.undo {
            group.retain(|c| !set.contains(c.tab.id.as_str()));
        }
        self.undo.retain(|group| !group.is_empty());
        self.archived_count = self
            .archived_count
            .saturating_sub(u64::try_from(removed).unwrap_or(u64::MAX));
        delta.remove.extend(targets);
    }

    pub fn clear_archive(&mut self, delta: &mut Delta) {
        let open: HashSet<String> = self.open.iter().map(|t| t.id.clone()).collect();
        if let Some(archive) = &mut self.archive {
            archive.clear();
        }
        self.archived_count = 0;
        for group in &mut self.undo {
            group.retain(|c| open.contains(&c.tab.id));
        }
        self.undo.retain(|group| !group.is_empty());
        delta.clear_archived = true;
    }

    pub fn receive_tabs(
        &mut self,
        incoming: &[IncomingTab],
        known: &HashSet<String>,
        now: i64,
        new_id: &mut dyn FnMut() -> String,
        delta: &mut Delta,
    ) -> Vec<Tab> {
        let mut held: HashSet<String> = known.clone();
        held.extend(
            self.open
                .iter()
                .chain(self.archive.iter().flatten())
                .filter_map(|t| t.received_key.clone()),
        );
        let mut sorted: Vec<&IncomingTab> = incoming.iter().collect();
        sorted.sort_by_key(|t| t.sent_ms);
        let mut opened = Vec::new();
        for tab in sorted {
            if held.contains(&tab.key) || !is_syncable_url(&tab.url) {
                continue;
            }
            held.insert(tab.key.clone());
            let request = OpenRequest {
                title: Some(tab.title.clone()),
                selecting: false,
                space_id: tab.space_id.clone(),
                received: Some(Received {
                    key: tab.key.clone(),
                    from_device: tab.from_device.clone(),
                }),
                ..OpenRequest::new(tab.url.clone(), TabOrigin::Sent)
            };
            opened.push(self.open_tab(&request, now, new_id(), delta));
        }
        opened
    }

    pub fn add_shared_tab(
        &mut self,
        shared: &SharedTab,
        known: &HashSet<String>,
        now: i64,
        id: String,
        delta: &mut Delta,
    ) -> Option<Tab> {
        if known.contains(&shared.key) || !is_syncable_url(&shared.url) {
            return None;
        }
        if self
            .open
            .iter()
            .chain(self.archive.iter().flatten())
            .any(|t| t.received_key.as_deref() == Some(shared.key.as_str()))
        {
            return None;
        }
        let request = OpenRequest {
            title: Some(shared.title.clone()),
            selecting: shared.selecting,
            space_id: shared.space_id.clone(),
            received: Some(Received {
                key: shared.key.clone(),
                from_device: None,
            }),
            ..OpenRequest::new(shared.url.clone(), TabOrigin::Share)
        };
        Some(self.open_tab(&request, now, id, delta))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingTab {
    pub key: String,
    pub url: String,
    pub title: String,
    pub from_device: Option<String>,
    pub sent_ms: i64,
    pub space_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedTab {
    pub key: String,
    pub url: String,
    pub title: String,
    pub space_id: Option<String>,
    pub selecting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedMatchKind {
    Tied,
    MovedOn,
    SameAddress,
}

#[must_use]
pub fn tab_for_remote<'a>(
    open: &'a [Tab],
    url: &str,
    space_id: Option<&str>,
    pinned_key: Option<&str>,
) -> Option<(&'a Tab, PinnedMatchKind)> {
    let in_space: Vec<&Tab> = open
        .iter()
        .filter(|t| t.space_id.as_deref() == space_id)
        .collect();
    if let Some(key) = pinned_key {
        let tied = in_space
            .iter()
            .filter(|t| t.pinned_key.as_deref() == Some(key))
            .fold(None, |best: Option<&Tab>, tab| match best {
                Some(best) if best.last_active_ms >= tab.last_active_ms => Some(best),
                _ => Some(tab),
            });
        if let Some(tied) = tied {
            let kind = if tied.url == url {
                PinnedMatchKind::Tied
            } else {
                PinnedMatchKind::MovedOn
            };
            return Some((tied, kind));
        }
    }
    in_space
        .into_iter()
        .find(|t| t.url == url && (pinned_key.is_none() || t.pinned_key.is_none()))
        .map(|t| (t, PinnedMatchKind::SameAddress))
}

#[must_use]
pub fn tab_matches_query(tab: &Tab, query: &str) -> bool {
    let needle = fold(query.trim());
    if needle.is_empty() {
        return true;
    }
    let title = if tab.is_private {
        format!("Incognito {}", tab.title)
    } else {
        tab.title.clone()
    };
    fold(&title).contains(&needle) || fold(&tab.url).contains(&needle)
}

fn fold(text: &str) -> String {
    use icu_normalizer::DecomposingNormalizerBorrowed;
    use icu_properties::CodePointMapData;
    use icu_properties::props::{GeneralCategory, GeneralCategoryGroup};
    let categories = CodePointMapData::<GeneralCategory>::new();
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(text)
        .chars()
        .filter(|c| !GeneralCategoryGroup::Mark.contains(categories.get(*c)))
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod tests;
