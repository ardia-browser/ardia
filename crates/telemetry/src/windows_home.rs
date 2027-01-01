use std::sync::OnceLock;

use crate::sanitize::compile;

const PREFIX_RE: &str = r#"(?i)(?:^|[^A-Za-z0-9_.:\\])(\\\\[?.]\\[A-Za-z]:\\users[\\/]|\\\\\\\\[?.]\\\\[A-Za-z]:\\\\users\\\\)|(?i)(?:^|[^A-Za-z0-9_.+-])((?:file://(?:[^/\s"'`<>\\]*/)?)[A-Za-z]:/users/|[A-Za-z]:(?:\\users[\\/]|/users[\\/]|\\\\users\\\\))|(?i)(?:^|[^A-Za-z0-9_.:\\])(\\\\(?:[?.]\\unc\\)?[^\\/:*?"<>|\s'`]+\\(?:[^\\/:*?"<>|\s'`]+\\)?users\\|\\\\\\\\(?:[?.]\\\\unc\\\\)?[^\\/:*?"<>|\s'`]+\\\\(?:[^\\/:*?"<>|\s'`]+\\\\)?users\\\\)"#;

fn is_ph(s: &str) -> bool {
    matches!(s, "[user]" | "<user>")
}

fn all_dots(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b == b'.')
}

fn valid_unc(hit: &str, esc: bool) -> bool {
    let d = if esc { r"\\" } else { r"\" };
    let mut s: Vec<&str> = hit.split(d).skip(2).collect();
    s.truncate(s.len().saturating_sub(2));
    if s.len() >= 2 && matches!(s[0], "?" | ".") && s[1].eq_ignore_ascii_case("unc") {
        s.drain(..2);
    }
    !s.is_empty()
        && s.into_iter()
            .all(|p| !p.is_empty() && !all_dots(p) && p != "?" && !p.eq_ignore_ascii_case("unc"))
}

fn win_name_end(
    text: &str,
    ns: usize,
    from: usize,
    cfg: (bool, u8, Option<char>, bool),
) -> Option<usize> {
    let (esc, sep, q, eq) = cfg;
    let (tail, quoted) = (&text[from..], q.is_some());
    let (mut sp, mut words, mut prev) = (false, 1usize, None::<char>);
    for (rel, ch) in tail.char_indices().take_while(|(rel, _)| *rel < 256) {
        let (i, next) = (from + rel, tail[rel + ch.len_utf8()..].chars().next());
        if ch == '<' || ch.is_control() || (ch != ' ' && ch.is_whitespace()) {
            break;
        }
        let apos =
            prev.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric);
        if ch == ' ' {
            if !quoted && sp {
                break;
            }
            sp = true;
            continue;
        }
        let cap = match ch {
            c if q == Some(c) && !(c == '\'' && apos) => Some(usize::MAX),
            '\\' if esc && text[i..].starts_with(r"\\") => Some(6),
            '\\' if esc && eq && next == Some('"') => Some(usize::MAX),
            '\\' if !esc => Some(if sep == b'\\' { 6 } else { 4 }),
            '/' if !esc && next != Some('/') => Some(if sep == b'/' { 6 } else { 4 }),
            ':' if !matches!(next, Some('\\' | '/')) => Some(3),
            '>' | '|' | '*' | '?' => Some(4),
            _ => None,
        };
        if let Some(cap) = cap {
            if !sp && (rel > 0 || from > ns) && (quoted || words <= cap) {
                return Some(i);
            }
            break;
        }
        if (!quoted && (matches!(ch, '"' | '`') || (ch == '\'' && (sp || !apos))))
            || matches!(ch, '\\' | '/' | ':')
        {
            break;
        }
        if sp {
            words += 1;
            sp = false;
            if !quoted && words > 6 {
                break;
            }
        }
        prev = Some(ch);
    }
    let mut end = from;
    for (rel, ch) in tail.char_indices() {
        let next = tail[rel + ch.len_utf8()..].chars().next();
        if ch.is_whitespace()
            || ch.is_control()
            || "\\/\"<>:|*?".contains(ch)
            || (ch == '\'' && !next.is_some_and(char::is_alphanumeric))
        {
            break;
        }
        end = from + rel + ch.len_utf8();
    }
    while end > ns && !is_ph(&text[ns..end]) && text[..end].ends_with(|c| ".,;:!?)]}".contains(c)) {
        end -= 1;
    }
    (end > ns).then_some(end)
}

pub(crate) fn redact_windows_home_paths(text: &str) -> String {
    static PREFIX: OnceLock<regex::Regex> = OnceLock::new();
    let re = PREFIX.get_or_init(|| compile(PREFIX_RE));
    let bytes = text.as_bytes();
    let (mut out, mut copied, mut at) = (String::new(), 0usize, 0usize);
    while let Some(caps) = re.captures_at(text, at) {
        let Some((m, unc)) = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map(|m| (m, false))
            .or_else(|| caps.get(3).map(|m| (m, true)))
        else {
            break;
        };
        let (ps, ns, hit) = (m.start(), m.end(), m.as_str());
        let esc = hit.ends_with(r"\\");
        if ns >= bytes.len()
            || bytes[ns] == hit.as_bytes()[hit.len() - 1]
            || (unc && !valid_unc(hit, esc))
        {
            at = ns.max(at + 1);
            continue;
        }
        let rest = &text[ns..];
        let dots = rest.bytes().take_while(|&b| b == b'.').count();
        if (rest.starts_with("[user]") || rest.starts_with("<user>"))
            && (rest.len() == 6
                || rest[6..].starts_with(|c: char| {
                    c.is_whitespace() || "\\/\"'`.,;:!?)]}<>|*?".contains(c)
                }))
        {
            at = ns + 6;
            continue;
        }
        if dots > 0
            && (rest.len() == dots
                || rest[dots..].starts_with(|c: char| c.is_whitespace() || matches!(c, '\\' | '/')))
        {
            at = ns + dots;
            continue;
        }
        let has_ph = rest.starts_with("<user>");
        if !has_ph
            && rest.starts_with(|c: char| {
                c.is_whitespace() || c.is_control() || "\\/\"'`:<>|*?".contains(c)
            })
        {
            at = ns;
            continue;
        }
        let q = text[..ps]
            .chars()
            .next_back()
            .filter(|c| "\"'`".contains(*c));
        let eq = q == Some('"')
            && ps >= 2
            && bytes[ps - 2] == b'\\'
            && (ps < 3 || bytes[ps - 3] != b'\\');
        let sep = hit.as_bytes()[hit.len() - if esc { 8 } else { 7 }];
        let end = win_name_end(
            text,
            ns,
            if has_ph { ns + 6 } else { ns },
            (esc, sep, q, eq),
        );
        if let Some(end) = end
            && !is_ph(&text[ns..end])
            && !all_dots(&text[ns..end])
        {
            out.push_str(&text[copied..ns]);
            out.push_str("[user]");
            copied = end;
        }
        at = end.unwrap_or(ns).max(at + 1);
    }
    if copied == 0 {
        return text.to_owned();
    }
    out.push_str(&text[copied..]);
    out
}
