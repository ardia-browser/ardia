use std::sync::OnceLock;

use regex::Regex;

use crate::sanitize::compile;

const PREFIX_RE: &str = r#"(?i)(?:^|[^A-Za-z0-9_.:\\])(\\\\[?.]\\[A-Za-z]:\\users[\\/]|\\\\\\\\[?.]\\\\[A-Za-z]:\\\\users\\\\)|(?i)(?:^|[^A-Za-z0-9_.+-])((?:file://(?:[^/\s"'`<>\\]*/)?)[A-Za-z]:/users/|[A-Za-z]:(?:\\users[\\/]|/users[\\/]|\\\\users\\\\))|(?i)(?:^|[^A-Za-z0-9_.:\\])(\\\\(?:[?.]\\unc\\)?[^\\/:*?"<>|\s'`]+\\(?:[^\\/:*?"<>|\s'`]+\\)?users[\\/]|\\\\\\\\(?:[?.]\\\\unc\\\\)?[^\\/:*?"<>|\s'`]+\\\\(?:[^\\/:*?"<>|\s'`]+\\\\)?users\\\\)|(?i)(?:^|[\s"'`(\[{=])(\\users[\\/]|\\\\users\\\\)"#;
const SKIP_RE: &str =
    r#"^(\[user\]|<user>)(?:[.,;:!?)\]}]+(?:[\s"'`<>]|$)|[\s"'`<>\\/|*?]|$)|^(\.+)(?:[\s\\/]|$)"#;
const BARE_RE: &str =
    r#"^(?:[^\s\x00-\x1f\x7f\\/:*?"<>|"'`]+(?:'[^\s\x00-\x1f\x7f\\/:*?"<>|"'`]+)*)"#;
const NEXT_RE: &str = r#"^ +(?:(?:de|del|della|da|do|dos|das|la|las|los|le|du|di|van|von|der|den|ten|ter|al|bin|ibn) +){0,3}(\p{Lu}[\p{L}\p{N}._-]*(?:'[\p{L}\p{N}._-]+)*)"#;
const TAIL: &str = ".,;:!?)]}";

fn is_ph(s: &str) -> bool {
    matches!(s, "[user]" | "<user>")
}

fn valid_unc(hit: &str, esc: bool) -> bool {
    let (d, n) = if esc { (r"\\", 9) } else { (r"\", 7) };
    let mut s: Vec<&str> = hit[..hit.len() - n].split(d).skip(2).collect();
    if s.len() >= 2 && matches!(s[0], "?" | ".") && s[1].eq_ignore_ascii_case("unc") {
        s.drain(..2);
    }
    !s.is_empty()
        && s.into_iter().all(|p| {
            !p.is_empty()
                && p != "?"
                && !p.eq_ignore_ascii_case("unc")
                && p.bytes().any(|b| b != b'.')
        })
}

fn bare_win_end(text: &str, ns: usize, from: usize) -> Option<usize> {
    static TOK: OnceLock<Regex> = OnceLock::new();
    static NEXT: OnceLock<Regex> = OnceLock::new();
    let trim = |s: usize, mut e: usize| {
        while e > s && !is_ph(&text[s..e]) && text[..e].ends_with(|c| TAIL.contains(c)) {
            e -= 1;
        }
        e
    };
    let init = |s: &str| {
        let mut c = s.chars();
        c.next().is_some_and(char::is_uppercase) && c.as_str() == "."
    };
    let tok = TOK.get_or_init(|| compile(BARE_RE));
    let mut cur = from + tok.find(&text[from..])?.end();
    let mut end = trim(ns, cur);
    if end <= ns {
        return None;
    }
    if !(end == cur || init(&text[ns..cur])) || !text[ns..end].starts_with(char::is_uppercase) {
        return Some(end);
    }
    let next_re = NEXT.get_or_init(|| compile(NEXT_RE));
    for _ in 1..6 {
        let Some(c) = next_re.captures(&text[cur..]) else {
            break;
        };
        let (re, ps) = (cur + c.get(0)?.end(), cur + c.get(1)?.start());
        if text[re..].starts_with(r":\") || text[re..].starts_with(":/") {
            break;
        }
        (end, cur) = (trim(ps, re), re);
        if end < re && !init(&text[ps..re]) {
            break;
        }
    }
    Some(end)
}

fn win_name_end(
    t: &str,
    ns: usize,
    from: usize,
    cfg: (bool, u8, Option<char>, bool),
) -> Option<usize> {
    let ((esc, sep, q, eq), tail, quoted) = (cfg, &t[from..], cfg.2.is_some());
    let (mut sp, mut words, mut sent, mut prev) = (false, 1usize, false, None::<char>);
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
            sent |= matches!(prev, Some('.' | '!'));
            sp = true;
            continue;
        }
        let cap = match ch {
            c if q == Some(c) && !(c == '\'' && apos) => Some(usize::MAX),
            '\\' if esc && t[i..].starts_with(r"\\") => Some(6),
            '\\' if esc && eq && next == Some('"') => Some(usize::MAX),
            '\\' if !esc => Some(if sep == b'\\' { 6 } else { 4 }),
            '/' if !esc && next != Some('/') => Some(if sep == b'/' { 6 } else { 4 }),
            ':' if !matches!(next, Some('\\' | '/')) => Some(3),
            '>' | '|' | '*' | '?' => Some(4),
            _ => None,
        };
        if let Some(cap) = cap {
            let allow = quoted || (words <= cap && !(sent && ":>|*?".contains(ch)));
            if !sp && (rel > 0 || from > ns) && allow {
                return Some(i);
            }
            break;
        }
        let hard = (!quoted && (matches!(ch, '"' | '`') || (ch == '\'' && (sp || !apos))))
            || matches!(ch, '\\' | '/' | ':');
        if hard
            || (sp && {
                words += 1;
                sp = false;
                !quoted && words > 6
            })
        {
            break;
        }
        prev = Some(ch);
    }
    bare_win_end(t, ns, from)
}

pub(crate) fn redact_windows_home_paths(text: &str) -> String {
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static SKIP: OnceLock<Regex> = OnceLock::new();
    let re = PREFIX.get_or_init(|| compile(PREFIX_RE));
    let skip_re = SKIP.get_or_init(|| compile(SKIP_RE));
    let (bytes, mut out, mut copied, mut at) = (text.as_bytes(), String::new(), 0, 0);
    while let Some(caps) = re.captures_at(text, at) {
        let Some((m, unc)) = (1..=4).find_map(|i| caps.get(i).map(|m| (m, i == 3))) else {
            break;
        };
        let (ps, ns, hit) = (m.start(), m.end(), m.as_str());
        let esc = hit.ends_with(r"\\");
        let dup = ns >= bytes.len() || bytes[ns] == hit.as_bytes()[hit.len() - 1];
        if dup || (unc && !valid_unc(hit, esc)) {
            at = ns.max(at + 1);
            continue;
        }
        let rest = &text[ns..];
        if let Some(c) = skip_re.captures(rest) {
            at = ns + c.get(1).or(c.get(2)).map_or(0, |m| m.end());
            continue;
        }
        let has_ph = rest.starts_with("<user>");
        let bad = |c: char| c.is_whitespace() || c.is_control() || "\\/\"'`:<>|*?".contains(c);
        if !has_ph && rest.starts_with(bad) {
            at = ns;
            continue;
        }
        let q = "'\"`".chars().find(|&c| text[..ps].ends_with(c));
        let eq =
            q == Some('"') && text[..ps - 1].ends_with('\\') && !text[..ps - 1].ends_with(r"\\");
        let sep = hit.as_bytes()[hit.len() - if esc { 8 } else { 7 }];
        let from = if has_ph { ns + 6 } else { ns };
        let end = win_name_end(text, ns, from, (esc, sep, q, eq));
        let rep = end.filter(|&e| !is_ph(&text[ns..e]) && text[ns..e].bytes().any(|b| b != b'.'));
        if let Some(e) = rep {
            out.push_str(&text[copied..ns]);
            out.push_str("[user]");
            copied = e;
        }
        at = end.unwrap_or(ns).max(at + 1);
    }
    if copied == 0 {
        return text.to_owned();
    }
    out + &text[copied..]
}
