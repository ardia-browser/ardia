use serde_json::Value;
use state::extension_rules;

use super::super::kit::bad;
use crate::ipc::ControlError;

struct SitePattern<'a> {
    scheme: &'a str,
    wildcard: bool,
    host: &'a str,
    port: Option<&'a str>,
}

fn valid_site_suffix(rest: &str) -> bool {
    match rest.find(['/', '\\', '?', '#']) {
        None => true,
        Some(at) => matches!(&rest[at..], "/" | "/*"),
    }
}

fn parse_site_pattern(pattern: &str) -> Option<SitePattern<'_>> {
    let (scheme, rest) = pattern.split_once("://")?;
    if !matches!(scheme, "*" | "http" | "https") {
        return None;
    }
    let authority = rest.strip_suffix("/*")?;
    if authority.is_empty() || authority.contains(['/', '\\', '?', '#']) {
        return None;
    }
    let (wildcard, authority) = match authority.strip_prefix("*.") {
        Some(stripped) => (true, stripped),
        None => (false, authority),
    };
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        let host = &authority[..=end];
        let after = &authority[end + 1..];
        let port = if after.is_empty() {
            None
        } else {
            let digits = after.strip_prefix(':')?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(digits)
        };
        (host, port)
    } else if let Some((host, digits)) = authority.split_once(':') {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (host, Some(digits))
    } else {
        (authority, None)
    };
    if host.is_empty() {
        return None;
    }
    Some(SitePattern {
        scheme,
        wildcard,
        host,
        port,
    })
}

fn valid_normalized_host(pattern: &str) -> bool {
    let Some(parsed) = parse_site_pattern(pattern) else {
        return false;
    };
    if parsed.host.starts_with('[') {
        return true;
    }
    let trimmed = parsed.host.trim_end_matches('.');
    !trimmed.is_empty()
        && !parsed.host.starts_with('.')
        && !parsed.host.contains("..")
        && !parsed.host.contains('*')
}

pub(super) fn extension_site_arg(typed: &str, field: &str) -> Result<String, ControlError> {
    let invalid = || bad(format!("{field}: {}", extension_rules::INVALID_SITE));
    if typed.chars().any(char::is_control) {
        return Err(invalid());
    }
    let trimmed = typed.trim();
    if trimmed.is_empty()
        || trimmed.len() > extension_rules::MAX_SITE_LENGTH
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(invalid());
    }
    let normalized = if let Some(rest) = trimmed.strip_prefix("*://") {
        if rest.contains("://") || !valid_site_suffix(rest) {
            return Err(invalid());
        }
        extension_rules::extension_site_pattern(rest)
    } else {
        let rest = match trimmed.split_once("://") {
            Some((_, rest)) => {
                if rest.contains("://") {
                    return Err(invalid());
                }
                rest
            }
            None => trimmed,
        };
        if !valid_site_suffix(rest) {
            return Err(invalid());
        }
        extension_rules::extension_site_pattern(trimmed)
    };
    let Some(pattern) = normalized else {
        return Err(invalid());
    };
    if pattern.len() > extension_rules::MAX_SITE_LENGTH || !valid_normalized_host(&pattern) {
        return Err(invalid());
    }
    Ok(pattern)
}

fn host_covers(
    outer_wildcard: bool,
    outer_host: &str,
    inner_wildcard: bool,
    inner_host: &str,
) -> bool {
    if outer_host == "*" {
        return true;
    }
    if inner_host == "*" {
        return false;
    }
    let outer = outer_host.trim_end_matches('.');
    let inner = inner_host.trim_end_matches('.');
    if outer.eq_ignore_ascii_case(inner) {
        return outer_wildcard || !inner_wildcard;
    }
    outer_wildcard
        && inner.len() > outer.len()
        && inner.as_bytes()[inner.len() - outer.len() - 1] == b'.'
        && inner[inner.len() - outer.len()..].eq_ignore_ascii_case(outer)
}

pub(super) fn site_covers(outer: &str, inner: &str) -> bool {
    let (Some(outer), Some(inner)) = (parse_site_pattern(outer), parse_site_pattern(inner)) else {
        return false;
    };
    let scheme_ok = outer.scheme == "*" || outer.scheme == inner.scheme;
    let port_ok = outer.port.is_none() || outer.port == inner.port;
    scheme_ok && port_ok && host_covers(outer.wildcard, outer.host, inner.wildcard, inner.host)
}

pub(super) fn site_overlaps(a: &str, b: &str) -> bool {
    let (Some(a), Some(b)) = (parse_site_pattern(a), parse_site_pattern(b)) else {
        return a == b;
    };
    let scheme_ok = a.scheme == "*" || b.scheme == "*" || a.scheme == b.scheme;
    let port_ok = a.port.is_none() || b.port.is_none() || a.port == b.port;
    let host_ok = host_covers(a.wildcard, a.host, b.wildcard, b.host)
        || host_covers(b.wildcard, b.host, a.wildcard, a.host);
    scheme_ok && port_ok && host_ok
}

pub(super) fn overlapping_uncovered_grant(row: &Value, wanted: &str) -> Option<String> {
    site_list(row)
        .into_iter()
        .find(|listed| site_overlaps(listed, wanted) && !site_covers(wanted, listed))
}

pub(super) fn revoke_problem(
    name: &str,
    row: &Value,
    site: &str,
    current_access: Option<&str>,
    specific_state: &str,
) -> Option<String> {
    if current_access.is_none() {
        return Some(format!(
            "{name} asks for no site access, so there's nothing to choose."
        ));
    }
    if current_access != Some(specific_state) {
        return Some(format!(
            "{name} isn't set to specific sites, so there's no site grant to revoke."
        ));
    }
    overlapping_uncovered_grant(row, site).map(|grant| {
        format!(
            "{name}'s grant {grant} overlaps {site} and covers sites beyond it; revoke {grant} directly instead."
        )
    })
}

pub(super) fn refusal_detail(err: &engine::EngineError) -> String {
    match err {
        engine::EngineError::Service { message, .. } => {
            let trimmed = message.trim();
            let trimmed = trimmed.strip_suffix('.').unwrap_or(trimmed);
            if trimmed.is_empty() {
                String::new()
            } else {
                format!(": {trimmed}")
            }
        }
        _ => String::new(),
    }
}

pub(super) fn site_list(row: &Value) -> Vec<String> {
    row.get("sites")
        .and_then(Value::as_array)
        .map(|s| {
            s.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn site_change_took(
    what: &str,
    options: &Value,
    actual_access: Option<&str>,
    sites: &[String],
    state_for: fn(&str) -> &'static str,
) -> bool {
    match what {
        "grantSite" => {
            actual_access == Some(state_for("specificSites"))
                && options["grantSite"]
                    .as_str()
                    .is_some_and(|wanted| sites.iter().any(|listed| site_covers(listed, wanted)))
        }
        "revokeSite" => {
            matches!(
                actual_access,
                Some(state) if state == state_for("specificSites") || state == state_for("onClick")
            ) && options["revokeSite"]
                .as_str()
                .is_some_and(|wanted| !sites.iter().any(|listed| site_overlaps(listed, wanted)))
        }
        _ => {
            actual_access
                == Some(state_for(
                    options["siteAccess"].as_str().unwrap_or_default(),
                ))
        }
    }
}
