use std::fmt;

use regex::{RegexBuilder, RegexSet, RegexSetBuilder};

use super::canonical_url;

pub const MAX_RULES: usize = 200;
pub const MAX_RULE_BYTES: usize = 1024;
const RULE_SIZE_LIMIT: usize = 256 * 1024;
const PATH_ORIGIN: &str = "http://pattern.invalid";
const REGEX_PREFIX: &str = "regex:";
const GLOB_PREFIX: &str = "glob:";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RuleKind {
    #[default]
    Glob,
    Regex,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IndexRule {
    kind: RuleKind,
    pattern: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleError {
    pub rule: String,
    pub reason: String,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "“{}”: {}", self.rule, self.reason)
    }
}

impl std::error::Error for RuleError {}

impl IndexRule {
    pub fn new(kind: RuleKind, pattern: &str) -> Result<Self, RuleError> {
        let pattern = pattern.trim();
        let refuse = |reason: &str| RuleError {
            rule: pattern.chars().take(80).collect(),
            reason: reason.to_owned(),
        };
        if pattern.is_empty() {
            return Err(refuse("Enter a site, a pattern or a regular expression."));
        }
        if pattern.len() > MAX_RULE_BYTES {
            return Err(refuse("This rule is too long."));
        }
        let rule = Self {
            kind,
            pattern: pattern.to_owned(),
        };
        let source = rule.source().map_err(|reason| refuse(&reason))?;
        RegexBuilder::new(&source)
            .case_insensitive(true)
            .size_limit(RULE_SIZE_LIMIT)
            .build()
            .map_err(|error| refuse(&regex_reason(&error)))?;
        Ok(rule)
    }

    pub fn parse(raw: &str) -> Result<Self, RuleError> {
        let raw = raw.trim();
        match (
            raw.strip_prefix(REGEX_PREFIX),
            raw.strip_prefix(GLOB_PREFIX),
        ) {
            (Some(pattern), _) => Self::new(RuleKind::Regex, pattern),
            (None, Some(pattern)) => Self::new(RuleKind::Glob, pattern),
            (None, None) => Self::new(RuleKind::Glob, raw),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> RuleKind {
        self.kind
    }

    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    #[must_use]
    pub fn to_setting(&self) -> String {
        match self.kind {
            RuleKind::Glob => self.pattern.clone(),
            RuleKind::Regex => format!("{REGEX_PREFIX}{}", self.pattern),
        }
    }

    fn source(&self) -> Result<String, String> {
        match self.kind {
            RuleKind::Regex => Ok(self.pattern.clone()),
            RuleKind::Glob => glob_source(&self.pattern),
        }
    }
}

fn regex_reason(error: &regex::Error) -> String {
    match error {
        regex::Error::CompiledTooBig(_) => "This regular expression is too complex.".to_owned(),
        other => {
            let text = other.to_string();
            let detail = text
                .lines()
                .rev()
                .find_map(|line| line.trim().strip_prefix("error: "))
                .unwrap_or("it can’t be read");
            format!("This isn’t a valid regular expression: {detail}.")
        }
    }
}

fn wildcard(text: &str, any: &str) -> String {
    text.split('*')
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(any)
}

fn glob_source(pattern: &str) -> Result<String, String> {
    if pattern.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("A pattern can’t contain spaces.".to_owned());
    }
    let (scheme, rest) = match pattern.split_once("://") {
        Some((scheme, rest)) if !scheme.contains(['/', '?', '#']) => {
            (scheme.to_ascii_lowercase(), rest)
        }
        _ => ("*".to_owned(), pattern),
    };
    let schemes: &[(&str, u16)] = match scheme.as_str() {
        "*" => &[("http", 80), ("https", 443)],
        "http" => &[("http", 80)],
        "https" => &[("https", 443)],
        _ => return Err("Only http and https pages are indexed.".to_owned()),
    };
    let split = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(split);
    if path.starts_with('\\') {
        return Err("Use / instead of \\ in a pattern.".to_owned());
    }
    if authority.contains('@') {
        return Err("Enter a site without a user name or password.".to_owned());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => match port.parse::<u16>() {
            Ok(port) => (host, Some(port)),
            Err(_) => return Err("The port must be a number up to 65535.".to_owned()),
        },
        None => (authority, None),
    };
    let host = host_source(host)?;
    let origins: Vec<String> = schemes
        .iter()
        .map(|(scheme, usual)| match port {
            None => format!(r"{scheme}://{host}(?::\d+)?"),
            Some(port) if port == *usual => format!("{scheme}://{host}"),
            Some(port) => format!("{scheme}://{host}:{port}"),
        })
        .collect();
    let path = serialized_path(path)?;
    let path = if path.is_empty() {
        r"(?:[/?#]|$)".to_owned()
    } else {
        let end = if path.ends_with(['*', '/']) {
            ""
        } else {
            r"(?:[/?#]|$)"
        };
        format!("{}{end}", wildcard(&path, ".*"))
    };
    Ok(format!("(?s)^(?:{}){path}", origins.join("|")))
}

fn serialized_path(path: &str) -> Result<String, String> {
    if path.is_empty() {
        return Ok(String::new());
    }
    url::Url::parse(&format!("{PATH_ORIGIN}{path}"))
        .ok()
        .and_then(|parsed| parsed.as_str().strip_prefix(PATH_ORIGIN).map(str::to_owned))
        .ok_or_else(|| "This isn’t a valid address.".to_owned())
}

fn host_source(host: &str) -> Result<String, String> {
    if host == "*" {
        return Ok(r"(?:\[[^/?#@\]]*\]|[^/?#@:]+)".to_owned());
    }
    let site = host.strip_prefix("*.").unwrap_or(host);
    if site.is_empty() {
        return Err("Enter a site, such as example.com.".to_owned());
    }
    if site.contains('*') {
        let plain = site
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'*'));
        return if plain {
            Ok(wildcard(site, r"[^/?#@:]*"))
        } else {
            Err("This isn’t a valid site name.".to_owned())
        };
    }
    let site =
        super::normalize_site(site).ok_or_else(|| "This isn’t a valid site name.".to_owned())?;
    Ok(format!(r"(?:[^/?#@:]+\.)?{}", regex::escape(&site)))
}

fn comparable(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(canonical_url(url)).ok()?;
    if let Some(host) = parsed.host_str().and_then(|host| host.strip_suffix('.')) {
        let host = host.trim_end_matches('.').to_owned();
        parsed.set_host(Some(&host)).ok()?;
    }
    Some(parsed.into())
}

#[must_use]
pub const fn admits(allowlist_empty: bool, allowed: bool, blocked: bool) -> bool {
    !blocked && (allowlist_empty || allowed)
}

#[derive(Clone, Debug, Default)]
struct RuleSet {
    written: Vec<String>,
    matcher: Option<RegexSet>,
    broken: bool,
}

impl RuleSet {
    fn compile(written: &[String]) -> Self {
        let (mut sources, mut broken) = (Vec::with_capacity(written.len()), false);
        for raw in written {
            match IndexRule::parse(raw).and_then(|rule| {
                rule.source().map_err(|reason| RuleError {
                    rule: raw.clone(),
                    reason,
                })
            }) {
                Ok(source) => sources.push(source),
                Err(_) => broken = true,
            }
        }
        let matcher = if sources.is_empty() {
            None
        } else {
            let built = RegexSetBuilder::new(&sources)
                .case_insensitive(true)
                .size_limit(RULE_SIZE_LIMIT.saturating_mul(sources.len()))
                .build();
            broken |= built.is_err();
            built.ok()
        };
        Self {
            written: written.to_vec(),
            matcher,
            broken,
        }
    }

    fn matches(&self, url: &str) -> bool {
        self.matcher.as_ref().is_some_and(|set| set.is_match(url))
    }
}

#[derive(Clone, Debug, Default)]
pub struct IndexRules {
    allow: RuleSet,
    block: RuleSet,
}

impl PartialEq for IndexRules {
    fn eq(&self, other: &Self) -> bool {
        self.is_for(&other.allow.written, &other.block.written)
    }
}

impl Eq for IndexRules {}

impl IndexRules {
    #[must_use]
    pub fn compile(allow: &[String], block: &[String]) -> Self {
        Self {
            allow: RuleSet::compile(allow),
            block: RuleSet::compile(block),
        }
    }

    #[must_use]
    pub fn is_for(&self, allow: &[String], block: &[String]) -> bool {
        self.allow.written == allow && self.block.written == block
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.allow.written.is_empty() && self.block.written.is_empty()
    }

    #[must_use]
    pub fn permits(&self, url: &str) -> bool {
        if self.is_empty() {
            return true;
        }
        let Some(url) = comparable(url) else {
            return false;
        };
        admits(
            self.allow.written.is_empty(),
            self.allow.matches(&url),
            self.allow.broken || self.block.broken || self.block.matches(&url),
        )
    }
}

pub fn normalize_rules(rules: &[String]) -> Result<Vec<String>, RuleError> {
    let mut kept: Vec<String> = Vec::with_capacity(rules.len());
    for raw in rules {
        let rule = IndexRule::parse(raw)?.to_setting();
        if kept.contains(&rule) {
            continue;
        }
        if kept.len() == MAX_RULES {
            return Err(RuleError {
                rule,
                reason: format!("A list holds at most {MAX_RULES} rules."),
            });
        }
        kept.push(rule);
    }
    Ok(kept)
}

#[must_use]
pub fn check_rules(rules: &[String]) -> bool {
    normalize_rules(rules).is_ok()
}
