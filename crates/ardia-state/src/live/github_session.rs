use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::github::parse_time;
use super::{
    LiveError, LiveErrorKind, LiveFilters, LiveItem, LiveSourceId, Mergeable, PullRequestInfo,
    PullRequestSection, ReviewState,
};

pub const PULLS_PAGE_URL: &str = "https://github.com/pulls/authored";
pub const SIGN_IN_URL: &str = "https://github.com/login";
pub const SIGNED_OUT_MESSAGE: &str = "Sign in to github.com in this profile";

pub const PULLS_PAGE_SCRIPT: &str = include_str!("github_pulls.js");

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn rows<'a>(page: &'a Value, key: &str) -> &'a [Value] {
    page.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn section_items(
    page: &Value,
    key: &str,
    section: PullRequestSection,
    reviews: &HashMap<&str, &str>,
    conflicts: &HashSet<&str>,
    seen: &mut HashSet<String>,
) -> Vec<LiveItem> {
    let mut out = Vec::new();
    for row in rows(page, key) {
        let (Some(id), Some(repo), Some(title)) =
            (text(row, "id"), text(row, "repo"), text(row, "title"))
        else {
            continue;
        };
        let number = row.get("number").and_then(Value::as_u64).unwrap_or(0);
        if number == 0 || !seen.insert(id.to_owned()) {
            continue;
        }
        let author = text(row, "author");
        let review = match reviews.get(id).copied() {
            Some("APPROVED") => Some(ReviewState::Approved),
            Some("CHANGES_REQUESTED") => Some(ReviewState::ChangesRequested),
            Some("REVIEW_REQUIRED") => Some(ReviewState::Required),
            _ => None,
        };
        let conflicting =
            text(row, "category") == Some("MERGE_CONFLICTS") || conflicts.contains(id);
        out.push(LiveItem {
            id: format!("github:{id}"),
            source: LiveSourceId::Github,
            url: text(row, "url").unwrap_or_default().to_owned(),
            title: title.to_owned(),
            subtitle: format!("{repo} #{number}"),
            icon: None,
            updated_at: parse_time(text(row, "updatedAt").unwrap_or_default()),
            section: Some(section),
            pr: Some(PullRequestInfo {
                number,
                repo: repo.to_owned(),
                author: author.unwrap_or("ghost").to_owned(),
                author_avatar: author
                    .map(|login| format!("https://github.com/{login}.png?size=64")),
                draft: row.get("draft").and_then(Value::as_bool).unwrap_or(false),
                head_ref: String::new(),
                base_ref: String::new(),
                review,
                mergeable: if conflicting {
                    Mergeable::Conflicting
                } else {
                    Mergeable::Unknown
                },
                checks: Vec::new(),
                comments: row.get("comments").and_then(Value::as_u64).unwrap_or(0),
                unresolved_threads: 0,
                additions: 0,
                deletions: 0,
                changed_files: 0,
                stack: None,
            }),
            doc: None,
        });
    }
    out
}

pub fn map_pulls_page(page: &Value, filters: &LiveFilters) -> Result<Vec<LiveItem>, LiveError> {
    if page.get("signedOut").and_then(Value::as_bool) == Some(true) {
        return Err(LiveError::new(
            LiveErrorKind::SessionSignedOut,
            SIGNED_OUT_MESSAGE,
        ));
    }
    if let Some(problem) = text(page, "error") {
        return Err(LiveError::new(LiveErrorKind::Other, problem));
    }
    if !page.get("authored").is_some_and(Value::is_array) {
        return Err(LiveError::new(
            LiveErrorKind::Other,
            "GitHub's pull request page has a shape Ardia doesn't read",
        ));
    }
    let reviews: HashMap<&str, &str> = rows(page, "deferred")
        .iter()
        .filter_map(|d| Some((text(d, "id")?, text(d, "review")?)))
        .collect();
    let conflicts: HashSet<&str> = rows(page, "conflicts")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if filters.authored {
        out.extend(section_items(
            page,
            "authored",
            PullRequestSection::Authored,
            &reviews,
            &conflicts,
            &mut seen,
        ));
    }
    if filters.review_requests {
        out.extend(section_items(
            page,
            "reviewRequested",
            PullRequestSection::Review,
            &reviews,
            &conflicts,
            &mut seen,
        ));
    }
    Ok(out)
}
