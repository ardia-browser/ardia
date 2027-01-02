use browsing::history_index::{
    FullTextHit, HitKind, IndexStatus, KEEP_FOREVER, MAX_RETENTION_DAYS, MAX_RULES, QueryScope,
    normalize_rules, normalize_site, parse_full_text_query, valid_retention_setting,
};
use serde_json::{Value, json};
use state::ProfileId;
use state::actions::Action;
use state::settings::SettingsPatch;
use storage::full_text::Purge;

use super::kit::{bad, failed, now, or_done, profile_arg, refused};
use super::schema;
use super::table::{Done, SocketMethod, method};
use crate::coordinator::AppCoordinator;
use crate::ipc::ControlError;

const DEFAULT_LIMIT: u64 = 20;
const MAX_LIMIT: i64 = 100;
const ALLOW_KEY: &str = "historyFullTextAllowRules";
const BLOCK_KEY: &str = "historyFullTextBlockRules";
const SEARCH: &str = "history.text.search";

pub const OFF: &str = "Page text search is off, so there is no page text to search or manage. Only a person can turn it on: Settings › General › Privacy › Search the text of pages.";
const LOCKED: &str = "Ardia couldn't read the key for stored page text. Unlock this device's keychain, then try again.";
const UNAVAILABLE: &str =
    "Stored page text isn't available right now. Open a page in Ardia, then try again in a minute.";

fn unavailable(status: IndexStatus) -> ControlError {
    match status {
        IndexStatus::Off => refused(OFF),
        IndexStatus::KeyUnavailable => failed(LOCKED),
        IndexStatus::Opening | IndexStatus::Ready | IndexStatus::Unavailable => failed(UNAVAILABLE),
    }
}

fn require_on(c: &AppCoordinator) -> Result<(), ControlError> {
    if now(c).settings.history_full_text_enabled {
        Ok(())
    } else {
        Err(refused(OFF))
    }
}

fn row(hit: &FullTextHit) -> Value {
    let snippet: String = hit.snippet.iter().map(|part| part.text.as_str()).collect();
    let matched: Vec<&str> = hit
        .snippet
        .iter()
        .filter(|part| part.matched)
        .map(|part| part.text.as_str())
        .collect();
    json!({
        "url": hit.url,
        "title": hit.title,
        "kind": match hit.kind {
            HitKind::Page => "page",
            HitKind::Post => "post",
            HitKind::Link => "link",
        },
        "sourceUrl": hit.source_url,
        "snippet": snippet,
        "matched": matched,
        "seen": hit.visited_ms,
    })
}

fn unread_scope(piece: &str) -> bool {
    let named = |name: &str| {
        piece
            .get(..name.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(name))
    };
    (named("site:") || named("url:")) && parse_full_text_query(piece).scope == QueryScope::Global
}

fn search(c: &AppCoordinator, connection: u64, p: Value, done: Done) {
    or_done!(require_on(c), done);
    let profile = or_done!(profile_arg(&now(c), p.get("profile")), done);
    let query = p.get("query").and_then(Value::as_str).unwrap_or_default();
    if let Some(unread) = query.split_whitespace().find(|piece| unread_scope(piece)) {
        return done(Err(bad(format!(
            "“{unread}” can't be read. Use site:example.com or url:https://example.com/page."
        ))));
    }
    let limit = p
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LIMIT) as usize;
    let reply = c.search_full_text_history(&profile, query, limit);
    let weak = c.weak();
    c.spawn(async move {
        let found = reply.await.unwrap_or(Err(IndexStatus::Unavailable));
        let admitted = weak
            .upgrade()
            .ok_or_else(|| failed(crate::ipc::LEFT_BEFORE_ANSWER))
            .and_then(|c| {
                c.control_admits(connection, SEARCH)
                    .and_then(|()| require_on(&c))
            });
        done(admitted.and_then(|()| match found {
            Ok(hits) => Ok(json!({
                "items": super::targets::within_budget(hits.iter().map(row).collect()),
                "profile": profile.as_str(),
            })),
            Err(status) => Err(unavailable(status)),
        }));
    });
}

fn status(c: &AppCoordinator, _: u64, _: Value, done: Done) {
    let settings = now(c).settings.clone();
    let about = move |state: &str, pages: Option<u64>, bytes: Option<u64>| {
        json!({
            "state": state,
            "pages": pages,
            "bytes": bytes,
            "keepDays": settings.history_full_text_retention_days,
            "allow": settings.history_full_text_allow_rules,
            "block": settings.history_full_text_block_rules,
        })
    };
    if require_on(c).is_err() {
        return done(Ok(about("off", None, None)));
    }
    let reply = c.history_index_stats();
    c.spawn(async move {
        done(Ok(
            match reply.await.unwrap_or(Err(IndexStatus::Unavailable)) {
                Ok(stats) => about("ready", Some(stats.pages), Some(stats.bytes)),
                Err(IndexStatus::KeyUnavailable) => about("locked", None, None),
                Err(_) => about("unavailable", None, None),
            },
        ));
    });
}

fn change(c: &AppCoordinator, values: Vec<(&str, Value)>) {
    let values = values.into_iter().map(|(key, to)| (key.to_owned(), to));
    c.dispatch_quietly(Action::UpdateSettings {
        patch: SettingsPatch(values.collect()),
        from_sync: false,
    });
}

fn given(p: &Value, key: &str) -> Vec<String> {
    let listed = p.get(key).and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn rules(c: &AppCoordinator, _: u64, p: &Value) -> Result<Value, ControlError> {
    require_on(c)?;
    let settings = now(c).settings.clone();
    let list = p.get("list").and_then(Value::as_str);
    let readable = |rules: &[String]| normalize_rules(rules).map_err(|e| bad(e.to_string()));
    let (add, remove) = (readable(&given(p, "add"))?, readable(&given(p, "remove"))?);
    if add.is_empty() && remove.is_empty() {
        return Err(bad("history.text.rules needs rules to add or remove."));
    }
    if list.is_none() && !add.is_empty() {
        return Err(bad("history.text.rules needs the list to add rules to."));
    }
    let lists = [
        ("allow", ALLOW_KEY, &settings.history_full_text_allow_rules),
        ("block", BLOCK_KEY, &settings.history_full_text_block_rules),
    ];
    let named = lists
        .into_iter()
        .filter(|(name, _, _)| list.is_none_or(|list| list == *name));
    let held = |rule: &String| named.clone().any(|(_, _, rules)| rules.contains(rule));
    if let Some(missing) = remove.iter().find(|rule| !held(rule)) {
        return Err(bad(format!(
            "“{missing}” isn't a rule, so nothing was changed."
        )));
    }
    let mut changed = Vec::new();
    for (_, key, rules) in named.clone() {
        let mut kept = rules.clone();
        kept.retain(|rule| !remove.contains(rule));
        kept.extend(add.iter().cloned());
        changed.push((key, readable(&kept)?.into()));
    }
    change(c, changed);
    let settings = now(c).settings.clone();
    Ok(json!({
        "allow": settings.history_full_text_allow_rules,
        "block": settings.history_full_text_block_rules,
    }))
}

fn keep(c: &AppCoordinator, _: u64, p: &Value) -> Result<Value, ControlError> {
    require_on(c)?;
    let days = p
        .get("days")
        .and_then(Value::as_u64)
        .and_then(|days| u32::try_from(days).ok())
        .filter(|days| valid_retention_setting(*days))
        .ok_or_else(|| {
            bad(format!(
                "days is {KEEP_FOREVER} to keep page text forever, or from 1 to {MAX_RETENTION_DAYS}."
            ))
        })?;
    change(c, vec![("historyFullTextRetentionDays", days.into())]);
    Ok(json!({ "keepDays": now(c).settings.history_full_text_retention_days }))
}

fn purge(c: &AppCoordinator, p: &Value) -> Result<Purge, ControlError> {
    let state = now(c);
    let named = p.get("profile").filter(|profile| !profile.is_null());
    let profile: Option<ProfileId> = named
        .map(|profile| profile_arg(&state, Some(profile)))
        .transpose()?;
    let profile = profile.map(|profile| state.engine_profile(&profile));
    let all = p.get("all").and_then(Value::as_bool) == Some(true);
    let site = p.get("site").and_then(Value::as_str);
    let since = p.get("since").and_then(Value::as_i64);
    match (all, site, since) {
        (true, None, None) => Ok(profile.map_or(Purge::Everything, Purge::Profile)),
        (false, Some(site), None) => Ok(Purge::Site {
            domain: normalize_site(site)
                .ok_or_else(|| bad(format!("“{site}” isn't a site, such as example.com.")))?,
            profile,
        }),
        (false, None, Some(since)) => Ok(Purge::Range {
            profile,
            since_ms: Some(since),
            until_ms: i64::MAX,
        }),
        _ => Err(bad(
            "history.text.delete takes one of all: true, site or since.",
        )),
    }
}

fn delete(c: &AppCoordinator, _: u64, p: Value, done: Done) {
    or_done!(require_on(c), done);
    let reply = c.delete_history_index(or_done!(purge(c, &p), done));
    c.spawn(async move {
        done(
            reply
                .await
                .unwrap_or(Err(IndexStatus::Unavailable))
                .map(|deleted| json!({ "deleted": deleted }))
                .map_err(unavailable),
        );
    });
}

pub const METHODS: &[SocketMethod] = &[
    method! {
        "history.text.search", false, Later(search),
        "{items: [{url, title, kind: page | post | link, sourceUrl, snippet, matched, seen}], profile}",
        "Pages, posts and links whose text has every word of the query, newest first. url is the exact page, post or link to open, sourceUrl the page it was seen on. Refused while page text search is off",
        schema::obj(json!({
            "profile": schema::profile(),
            "query": schema::text("Words to find, each matched from its start; site:example.com or url:https://… narrows it"),
            "limit": schema::int("At most this many items (default 20)", Some(1), Some(MAX_LIMIT))
        }), &["query"])
    },
    method! {
        "history.text.status", false, Later(status),
        "{state: off | ready | locked | unavailable, pages, bytes, keepDays, allow, block}",
        "Whether page text search is on, how many pages it holds, the space they take, how many days they are kept (0 is forever) and its rules",
        schema::empty()
    },
    method! {
        "history.text.rules", true, Now(rules), "{allow, block}",
        "Add or remove rules for which pages' text is stored. A rule is a pattern (example.com, x.com/*/status/*) or regex: and a regular expression. Blocked pages already stored are deleted",
        schema::obj(json!({
            "list": schema::one_of(&["allow", "block"], "Which list to change; a block rule always wins. Needed to add; left out, rules are removed from both"),
            "add": schema::ids("Rules to add", MAX_RULES as u64),
            "remove": schema::ids("Rules to remove; if one is missing, nothing changes", MAX_RULES as u64)
        }), &[])
    },
    method! {
        "history.text.keep", true, Now(keep), "{keepDays}",
        "Keep page text for this many days; older text is deleted automatically",
        schema::obj(json!({
            "days": schema::int("Days, or 0 to keep it forever", Some(0), Some(i64::from(MAX_RETENTION_DAYS)))
        }), &["days"])
    },
    method! {
        "history.text.delete", true, Later(delete), "{deleted}",
        "Delete stored page text: all of it, one site's or everything since a time. History itself stays",
        schema::obj(json!({
            "profile": schema::id("Only this profile; every profile when left out"),
            "all": schema::bool("Everything"),
            "site": schema::text("A site and its subdomains, such as example.com"),
            "since": schema::int("Milliseconds since 1970", Some(0), None)
        }), &[])
    },
];

#[cfg(test)]
mod tests;
