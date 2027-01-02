use super::text::{IndexKey, Script, fold, keys_for_run, runs};
use super::{MAX_QUERY_TERMS, canonical_url, normalize_site, url_host};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryScope {
    Global,
    Site(String),
    Url(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedQuery {
    pub scope: QueryScope,
    pub terms: Vec<String>,
}

fn scoped<'a>(piece: &'a str, name: &str) -> Option<&'a str> {
    piece
        .get(..name.len())
        .filter(|head| head.eq_ignore_ascii_case(name))
        .and_then(|_| piece.get(name.len()..))
}

#[must_use]
pub fn parse_full_text_query(raw: &str) -> ParsedQuery {
    let mut scope = QueryScope::Global;
    let mut terms: Vec<String> = Vec::new();
    for piece in raw.split_whitespace() {
        if let Some(site) = scoped(piece, "site:") {
            if let Some(site) = normalize_site(site) {
                scope = QueryScope::Site(site);
            }
            continue;
        }
        if let Some(url) = scoped(piece, "url:") {
            let clean = canonical_url(url);
            if url_host(clean).is_some() {
                scope = QueryScope::Url(clean.to_owned());
            }
            continue;
        }
        let folded = fold(piece);
        for (_, run) in runs(&folded) {
            if terms.len() == MAX_QUERY_TERMS {
                break;
            }
            if !terms.iter().any(|term| term == run) {
                terms.push(run.to_owned());
            }
        }
    }
    ParsedQuery { scope, terms }
}

#[must_use]
pub fn lookup_keys(term: &str) -> Vec<IndexKey<'_>> {
    let mut keys = Vec::new();
    for (script, run) in runs(term) {
        let mut every = Vec::new();
        keys_for_run(script, run, |key| every.push(key));
        match script {
            Script::Word | Script::Symbol => keys.extend(every.pop()),
            Script::Unspaced => {
                let pairs = every.iter().filter(|key| key.is_pair()).count();
                keys.extend(every.into_iter().filter(|key| pairs == 0 || key.is_pair()));
            }
            Script::Gap => {}
        }
    }
    keys.dedup();
    keys
}
