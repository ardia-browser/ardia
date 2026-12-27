use super::{Backup, DAILY_BACKUP, LoadOptions, MIGRATION_BACKUP, SessionSource, backups, load};
use crate::BrowserState;
use crate::model::Millis;
use crate::persistence::DataDir;
use crate::persistence::migrations::table_rows;
use crate::tabs::{app_new_tab_address, is_new_tab_url};
use serde_json::{Map, Value};
use std::borrow::Cow;

pub(super) const LISTS_OF_CLOSED_PAGES: [&str; 5] = [
    "closedTabs",
    "closedWindows",
    "closedGroups",
    "deletedGroups",
    "cleanedTabs",
];

fn rows<'a>(session: &'a Map<String, Value>, key: &str) -> Cow<'a, [Value]> {
    match session.get(key) {
        Some(Value::Array(list)) => Cow::Borrowed(list),
        Some(Value::Object(table)) => Cow::Owned(table_rows(table)),
        _ => Cow::Borrowed(&[]),
    }
}

pub(super) fn holds_pages(session: &Map<String, Value>) -> bool {
    let shows_a_page = |tab: &Value| {
        let url = tab.get("url").and_then(Value::as_str).unwrap_or_default();
        !is_new_tab_url(&app_new_tab_address(url.to_owned()))
            || tab.get("pin").is_some_and(|pin| !pin.is_null())
    };
    let parked = session.get("parkedPins").and_then(Value::as_object);
    let mut parked = parked.into_iter().flat_map(Map::values);
    rows(session, "tabs").iter().any(shows_a_page)
        || parked.any(|park| {
            let tabs = park.get("tabs").and_then(Value::as_array);
            tabs.is_some_and(|tabs| !tabs.is_empty())
        })
}

pub(crate) fn opened_copy_is_from(
    dir: &DataDir,
    options: LoadOptions,
    now: Millis,
) -> Option<Millis> {
    let loaded = load(dir, options, now, |data| BrowserState::hydrate(data, now));
    let SessionSource::Backup { name, .. } = loaded.report.source else {
        return None;
    };
    let copies = backups(dir, &[DAILY_BACKUP, MIGRATION_BACKUP], now);
    let opened = copies.iter().find(|copy| copy.name == name)?;
    if opened.at <= now {
        return Some(opened.at);
    }
    let series = |copy: &Backup| copy.name.starts_with(DAILY_BACKUP);
    let written_before =
        |copy: &&Backup| series(copy) == series(opened) && copy.seq < opened.seq && copy.at <= now;
    let earlier = copies.iter().filter(written_before);
    earlier.map(|copy| copy.at).max()
}
