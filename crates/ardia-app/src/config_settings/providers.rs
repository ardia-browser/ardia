use std::collections::BTreeSet;

use serde_json::Value;

const MAX_PROVIDERS: usize = 32;
const MAX_PROVIDER_ROWS: usize = 200;
const QUERY_SLOT: &str = "{query}";
const PROVIDER_ENTRY_KEYS: &[&str] = &["keyword", "title", "global", "rows", "url", "suggest"];
const ROW_KEYS: &[&str] = &["title", "url", "subtitle", "icon"];

fn keyword_ok(value: &str) -> bool {
    (1..=32).contains(&value.chars().count())
        && !value
            .chars()
            .any(|c| c.is_whitespace() || "/?#:@.!".contains(c))
}

fn template_ok(template: &str) -> bool {
    template.contains(QUERY_SLOT)
        && ardia_state::omnibox::providers::provider_url(Some(&template.replace(QUERY_SLOT, "q")))
            .is_some()
}

fn remote_endpoint(template: &str) -> bool {
    if !template_ok(template) {
        return false;
    }
    let sample = template.replace(QUERY_SLOT, "q").to_lowercase();
    if sample.starts_with("https://") {
        return true;
    }
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|host| {
        sample
            .strip_prefix("http://")
            .and_then(|rest| rest.strip_prefix(host))
            .is_some_and(|rest| {
                let rest = rest.strip_prefix(':').map_or(rest, |port| {
                    port.trim_start_matches(|c: char| c.is_ascii_digit())
                });
                rest.starts_with('/') || rest.starts_with('?')
            })
    })
}

fn checked_rows(rows: &Value, at: &str, problems: &mut Vec<String>) -> Option<Vec<Value>> {
    let Some(rows) = rows.as_array() else {
        problems.push(format!("{at}.rows must be a list of {{ title, url }} rows"));
        return None;
    };
    if rows.len() > MAX_PROVIDER_ROWS {
        problems.push(format!(
            "{at}.rows has more than {MAX_PROVIDER_ROWS} rows; the rest are skipped"
        ));
    }
    let mut kept = Vec::new();
    for (index, row) in rows.iter().take(MAX_PROVIDER_ROWS).enumerate() {
        let here = format!("{at}.rows[{index}]");
        let Some(fields) = row.as_object() else {
            problems.push(format!("{here} must be an object with title and url"));
            continue;
        };
        let unknown: Vec<&str> = fields
            .keys()
            .map(String::as_str)
            .filter(|k| !ROW_KEYS.contains(k))
            .collect();
        if !unknown.is_empty() {
            problems.push(format!(
                "{here}: {} isn't a row field (title, url, subtitle, icon)",
                unknown.join(", ")
            ));
            continue;
        }
        let text = |k: &str| fields.get(k).and_then(Value::as_str);
        if text("title").is_none_or(|t| t.trim().is_empty()) {
            problems.push(format!("{here}.title must be a string"));
            continue;
        }
        if ardia_state::omnibox::providers::provider_url(text("url")).is_none() {
            problems.push(format!("{here}.url must be an http or https URL"));
            continue;
        }
        if fields.get("subtitle").is_some_and(|s| !s.is_string()) {
            problems.push(format!("{here}.subtitle must be a string"));
            continue;
        }
        if fields.get("icon").is_some_and(|i| {
            !i.is_null() && ardia_state::omnibox::providers::provider_icon(i.as_str()).is_none()
        }) {
            problems.push(format!(
                "{here}.icon must be an https URL or a small data:image"
            ));
            continue;
        }
        kept.push(row.clone());
    }
    Some(kept)
}

fn checked_entry(value: &Value, at: &str) -> (Option<Value>, Vec<String>) {
    let mut problems = Vec::new();
    let fail = |problems: Vec<String>, problem: String| {
        let mut problems = problems;
        problems.push(format!("{at}{problem}"));
        (None, problems)
    };
    let Some(fields) = value.as_object() else {
        return fail(problems, " must be an object".into());
    };
    let unknown: Vec<&str> = fields
        .keys()
        .map(String::as_str)
        .filter(|k| !PROVIDER_ENTRY_KEYS.contains(k))
        .collect();
    if !unknown.is_empty() {
        return fail(
            problems,
            format!(
                ": {} isn't a provider field ({})",
                unknown.join(", "),
                PROVIDER_ENTRY_KEYS.join(", ")
            ),
        );
    }
    let keyword = fields.get("keyword");
    if keyword.is_some_and(|k| !k.as_str().is_some_and(keyword_ok)) {
        return fail(
            problems,
            ".keyword must be 1 to 32 characters without spaces or / ? # : @ . !".into(),
        );
    }
    let limit = ardia_state::omnibox::providers::PROVIDER_TITLE_LIMIT;
    if fields.get("title").is_some_and(|t| {
        !t.as_str()
            .is_some_and(|t| !t.trim().is_empty() && t.chars().count() <= limit)
    }) {
        return fail(
            problems,
            format!(".title must be a string of 1 to {limit} characters"),
        );
    }
    let global = fields.get("global");
    if global.is_some_and(|g| !g.is_boolean()) {
        return fail(problems, ".global must be true or false".into());
    }
    let is_global = global == Some(&Value::Bool(true));
    if is_global && keyword.is_some() {
        return fail(
            problems,
            ": a provider with a keyword shows only in its keyword mode; drop global or the keyword"
                .into(),
        );
    }
    let url = fields.get("url");
    if url.is_some_and(|u| !u.as_str().is_some_and(template_ok)) {
        return fail(
            problems,
            format!(".url must be an http or https URL containing {QUERY_SLOT}"),
        );
    }
    if url.is_some() && keyword.is_none() {
        return fail(
            problems,
            ".url needs a keyword: it turns what you type after the keyword into a link".into(),
        );
    }
    let suggest = fields.get("suggest");
    if suggest.is_some_and(|s| !s.as_str().is_some_and(remote_endpoint)) {
        return fail(
            problems,
            format!(".suggest must be an https URL containing {QUERY_SLOT}"),
        );
    }
    if suggest.is_some() && keyword.is_none() && !is_global {
        return fail(
            problems,
            ".suggest without a keyword needs global: true, since it sends everything you type to that server".into(),
        );
    }
    let rows = match fields.get("rows") {
        None => None,
        Some(rows) => match checked_rows(rows, at, &mut problems) {
            None => return (None, problems),
            Some(rows) => Some(rows),
        },
    };
    if rows.is_none() && url.is_none() && suggest.is_none() {
        return fail(problems, " needs rows, url or suggest".into());
    }
    if rows.as_ref().is_some_and(Vec::is_empty) && url.is_none() && suggest.is_none() {
        return (None, problems);
    }
    let mut entry = fields.clone();
    if let Some(rows) = rows {
        entry.insert("rows".into(), Value::Array(rows));
    }
    (Some(Value::Object(entry)), problems)
}

pub fn provider_entries(value: &Value, name: &str) -> (Vec<Value>, Vec<String>) {
    let Some(list) = value.as_array() else {
        return (
            Vec::new(),
            vec![format!("{name} must be a list of providers")],
        );
    };
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    let mut keywords: BTreeSet<String> = BTreeSet::new();
    for (index, item) in list.iter().enumerate() {
        let at = format!("{name}[{index}]");
        if entries.len() >= MAX_PROVIDERS {
            problems.push(format!("{at}: at most {MAX_PROVIDERS} providers"));
            continue;
        }
        let (entry, found) = checked_entry(item, &at);
        problems.extend(found);
        let Some(entry) = entry else {
            continue;
        };
        let keyword = entry
            .get("keyword")
            .and_then(Value::as_str)
            .map(str::to_lowercase);
        if let Some(keyword) = &keyword {
            if keywords.contains(keyword) {
                problems.push(format!(
                    "{at}.keyword “{keyword}” is already used by another provider"
                ));
                continue;
            }
            keywords.insert(keyword.clone());
        }
        entries.push(entry);
    }
    (entries, problems)
}
