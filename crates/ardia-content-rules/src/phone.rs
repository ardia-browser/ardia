use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::FORMAT;
use crate::packer::{self, NetworkRule};
use crate::user_filters;

pub const PHONE_PREFIX: &str = "ardia-phone-";
pub const LONGEST_LIST_TEXT: usize = 16 * 1024 * 1024;
pub const LONGEST_FILTER_TEXT_TOTAL: usize = 32 * 1024 * 1024;
pub const LONGEST_INFLATED: u64 = 128 * 1024 * 1024;
pub const MOST_LISTS: usize = 64;
pub const LONGEST_LIST_ID: usize = 64;
const ACTION_MARK: &str = r#"{"action":"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListText {
    Bundled,
    Filters(String),
    Mine(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneList {
    pub id: String,
    pub text: ListText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListProblem {
    BadId,
    Duplicate,
    TooMany,
    Missing,
    TooLarge,
    NoRules,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub list_id: String,
    pub identifier: String,
    pub version: String,
    pub rule_count: u64,
    pub json: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Built {
    pub chunks: Vec<Chunk>,
    pub skipped: Vec<(String, ListProblem)>,
}

struct Loaded {
    lines: String,
    blocks: Vec<NetworkRule>,
    own_allows: Vec<NetworkRule>,
}

#[must_use]
pub fn is_list_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= LONGEST_LIST_ID
        && !id.starts_with('.')
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
        && !id.contains("..")
}

fn inflate_capped(path: &Path) -> Result<String, ListProblem> {
    let file = std::fs::File::open(path).map_err(|_| ListProblem::Missing)?;
    let mut text = String::new();
    flate2::read::DeflateDecoder::new(std::io::BufReader::new(file))
        .take(LONGEST_INFLATED.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|_| ListProblem::Missing)?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > LONGEST_INFLATED {
        return Err(ListProblem::TooLarge);
    }
    Ok(text)
}

fn allow_of(line: &str) -> Option<NetworkRule> {
    let rest = line.strip_prefix('a')?;
    let (header, json) = rest.split_once('\t')?;
    let priority = header
        .split('.')
        .find(|part| !part.is_empty())
        .map_or(Some(1), |part| part.parse::<i64>().ok())
        .unwrap_or(1);
    Some(NetworkRule {
        priority,
        exception: true,
        json: json.to_owned(),
    })
}

fn load(
    bundled_dir: Option<&Path>,
    list: &PhoneList,
    allows: &mut Vec<NetworkRule>,
    filter_budget: &mut usize,
) -> Result<Loaded, ListProblem> {
    match &list.text {
        ListText::Bundled => {
            let dir = bundled_dir.ok_or(ListProblem::Missing)?;
            let text = inflate_capped(&dir.join(format!("{}.rules", list.id)))?;
            let mut lines = String::with_capacity(text.len());
            for line in text.split('\n').filter(|line| !line.is_empty()) {
                if let Some(allow) = allow_of(line) {
                    allows.push(allow);
                } else {
                    lines.push_str(line);
                    lines.push('\n');
                }
            }
            Ok(Loaded {
                lines,
                blocks: Vec::new(),
                own_allows: Vec::new(),
            })
        }
        ListText::Filters(text) => {
            if text.len() > LONGEST_LIST_TEXT || text.len() > *filter_budget {
                return Err(ListProblem::TooLarge);
            }
            *filter_budget -= text.len();
            let (own_allows, blocks) = filter_rules(text);
            Ok(Loaded {
                lines: String::new(),
                blocks,
                own_allows,
            })
        }
        ListText::Mine(text) => {
            if text.len() > LONGEST_LIST_TEXT {
                return Err(ListProblem::TooLarge);
            }
            let (exceptions, blocks) = filter_rules(text);
            allows.extend(exceptions);
            Ok(Loaded {
                lines: String::new(),
                blocks,
                own_allows: Vec::new(),
            })
        }
    }
}

fn filter_rules(text: &str) -> (Vec<NetworkRule>, Vec<NetworkRule>) {
    user_filters::parse(text)
        .network_rules(&std::collections::BTreeSet::new())
        .into_iter()
        .partition(|rule| rule.exception)
}

fn version_of(json: &str) -> String {
    let digest = Sha256::digest(format!("{FORMAT}\n{json}").as_bytes());
    digest.iter().take(10).map(|b| format!("{b:02x}")).collect()
}

#[must_use]
pub fn build(bundled_dir: Option<&Path>, lists: &[PhoneList]) -> Built {
    let mut built = Built::default();
    let mut wanted: BTreeMap<&str, &PhoneList> = BTreeMap::new();
    for list in lists {
        if !is_list_id(&list.id) {
            built.skipped.push((list.id.clone(), ListProblem::BadId));
        } else if wanted.contains_key(list.id.as_str()) {
            built
                .skipped
                .push((list.id.clone(), ListProblem::Duplicate));
        } else if wanted.len() >= MOST_LISTS {
            built.skipped.push((list.id.clone(), ListProblem::TooMany));
        } else {
            wanted.insert(&list.id, list);
        }
    }
    let mut allows = Vec::new();
    let mut loaded = Vec::new();
    let mut filter_budget = LONGEST_FILTER_TEXT_TOTAL;
    for (id, list) in wanted {
        match load(bundled_dir, list, &mut allows, &mut filter_budget) {
            Ok(list) => loaded.push((id, list)),
            Err(problem) => built.skipped.push((id.to_owned(), problem)),
        }
    }
    for (id, list) in loaded {
        let mut extra = list.blocks;
        extra.extend(list.own_allows);
        extra.extend(allows.iter().cloned());
        let texts = if list.lines.is_empty() {
            Vec::new()
        } else {
            vec![list.lines]
        };
        let lists: Vec<String> = packer::lists(&texts, &extra)
            .into_iter()
            .filter(|json| json.contains(ACTION_MARK))
            .collect();
        if lists.is_empty() {
            built.skipped.push((id.to_owned(), ListProblem::NoRules));
            continue;
        }
        let total = lists.len();
        for (index, json) in lists.into_iter().enumerate() {
            built.chunks.push(Chunk {
                list_id: id.to_owned(),
                identifier: format!("{PHONE_PREFIX}{id}-{index}of{total}"),
                version: version_of(&json),
                rule_count: u64::try_from(json.matches(ACTION_MARK).count()).unwrap_or(u64::MAX),
                json,
            });
        }
    }
    built
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    fn rule(kind: &str, n: usize) -> String {
        format!(r#"{{"action":{{"type":"{kind}"}},"trigger":{{"url-filter":"r{n}"}}}}"#)
    }

    fn write_rules(dir: &Path, id: &str, text: &str) {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(text.as_bytes()).unwrap();
        std::fs::write(dir.join(format!("{id}.rules")), encoder.finish().unwrap()).unwrap();
    }

    fn bundled(id: &str) -> PhoneList {
        PhoneList {
            id: id.to_owned(),
            text: ListText::Bundled,
        }
    }

    #[test]
    fn each_list_gets_stable_chunks_that_carry_every_lists_allows() {
        let dir = tempfile::tempdir().unwrap();
        write_rules(
            dir.path(),
            "ads",
            &format!("b1\t{}\nb2\t{}\n", rule("block", 1), rule("block", 2)),
        );
        write_rules(
            dir.path(),
            "unbreak",
            &format!(
                "a1\t{}\nc\t{}\n",
                rule("ignore-previous-rules", 3),
                rule("css-display-none", 4)
            ),
        );
        let lists = [bundled("unbreak"), bundled("ads")];
        let built = build(Some(dir.path()), &lists);
        assert!(built.skipped.is_empty(), "{:?}", built.skipped);
        let ads: Vec<&Chunk> = built.chunks.iter().filter(|c| c.list_id == "ads").collect();
        assert_eq!(ads.len(), 1);
        assert_eq!(ads[0].identifier, "ardia-phone-ads-0of1");
        assert!(ads[0].json.contains("r3"));
        assert!(
            ads[0]
                .json
                .ends_with(&format!("{}]", packer::IGNORE_TOP_DOCUMENTS))
        );
        assert_eq!(ads[0].rule_count, 4);
        let again = build(Some(dir.path()), &[bundled("ads"), bundled("unbreak")]);
        assert_eq!(again, built);
        write_rules(dir.path(), "ads", &format!("b1\t{}\n", rule("block", 9)));
        let changed = build(Some(dir.path()), &lists);
        let unbreak = |b: &Built| {
            b.chunks
                .iter()
                .filter(|c| c.list_id == "unbreak")
                .map(|c| c.version.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(unbreak(&changed), unbreak(&built));
        assert_ne!(
            changed
                .chunks
                .iter()
                .find(|c| c.list_id == "ads")
                .unwrap()
                .version,
            ads[0].version
        );
    }

    #[test]
    fn a_subscribed_lists_exceptions_only_unblock_inside_that_list() {
        let dir = tempfile::tempdir().unwrap();
        write_rules(dir.path(), "ads", &format!("b1\t{}\n", rule("block", 1)));
        let filters = |id: &str, text: &str| PhoneList {
            id: id.to_owned(),
            text: ListText::Filters(text.to_owned()),
        };
        let lists = [
            bundled("ads"),
            filters("hostile", "||tracker.example^\n@@||ads.example^\n@@*\n"),
            filters("mine", "||other.example^\n"),
        ];
        let built = build(Some(dir.path()), &lists);
        let exceptions = |id: &str| {
            built
                .chunks
                .iter()
                .filter(|c| c.list_id == id)
                .map(|c| c.json.replace(packer::IGNORE_TOP_DOCUMENTS, ""))
                .collect::<String>()
                .matches("ignore-previous-rules")
                .count()
        };
        assert_eq!(exceptions("hostile"), 2);
        assert_eq!(exceptions("ads"), 0);
        assert_eq!(exceptions("mine"), 0);
    }

    #[test]
    fn my_filters_exceptions_unblock_every_list_and_skip_the_subscription_budget() {
        let dir = tempfile::tempdir().unwrap();
        write_rules(dir.path(), "ads", &format!("b1\t{}\n", rule("block", 1)));
        let piece = "||a.example^\n".repeat(LONGEST_LIST_TEXT / 13);
        let mut lists: Vec<PhoneList> = (0..2)
            .map(|n| PhoneList {
                id: format!("big{n}"),
                text: ListText::Filters(piece.clone()),
            })
            .collect();
        lists.push(bundled("ads"));
        lists.push(PhoneList {
            id: "my-filters".to_owned(),
            text: ListText::Mine("||other.example^\n@@||broken.example^\n".to_owned()),
        });
        let built = build(Some(dir.path()), &lists);
        assert_eq!(built.skipped, Vec::new());
        let ads: String = built
            .chunks
            .iter()
            .filter(|c| c.list_id == "ads")
            .map(|c| c.json.as_str())
            .collect();
        assert!(ads.contains("ignore-previous-rules"));
        assert!(ads.contains("broken"));
    }

    #[test]
    fn subscribed_filter_text_is_capped_across_every_list() {
        let piece = "||a.example^\n".repeat(LONGEST_LIST_TEXT / 13);
        let lists: Vec<PhoneList> = (0..3)
            .map(|n| PhoneList {
                id: format!("big{n}"),
                text: ListText::Filters(piece.clone()),
            })
            .collect();
        let built = build(None, &lists);
        assert_eq!(
            built.skipped,
            vec![("big2".to_owned(), ListProblem::TooLarge)]
        );
    }

    #[test]
    fn big_lists_split_under_webkits_rule_limit() {
        let dir = tempfile::tempdir().unwrap();
        let text: String = (0..(packer::RULE_BUDGET + 50))
            .map(|n| format!("b1\t{}\n", rule("block", n)))
            .collect();
        write_rules(dir.path(), "huge", &text);
        let built = build(Some(dir.path()), &[bundled("huge")]);
        assert_eq!(built.chunks.len(), 2);
        assert_eq!(built.chunks[1].identifier, "ardia-phone-huge-1of2");
        assert!(built.chunks.iter().all(|c| c.rule_count < 150_000));
    }

    #[test]
    fn hostile_ids_missing_files_and_filter_text_are_handled() {
        let dir = tempfile::tempdir().unwrap();
        let lists = vec![
            bundled("../escape"),
            bundled("Upper"),
            bundled(""),
            bundled("absent"),
            bundled("absent"),
            PhoneList {
                id: "custom".into(),
                text: ListText::Filters("||ads.example^\n@@||ok.example^\n! comment\n".into()),
            },
            PhoneList {
                id: "nothing".into(),
                text: ListText::Filters("! only comments\n".into()),
            },
            PhoneList {
                id: "oversized".into(),
                text: ListText::Filters("a".repeat(LONGEST_LIST_TEXT + 1)),
            },
        ];
        std::fs::write(dir.path().join("broken.rules"), b"not deflate").unwrap();
        let mut lists = lists;
        lists.push(bundled("broken"));
        let built = build(Some(dir.path()), &lists);
        let problem = |id: &str| {
            built
                .skipped
                .iter()
                .filter(|(skipped, _)| skipped == id)
                .map(|(_, p)| *p)
                .collect::<Vec<_>>()
        };
        assert_eq!(problem("../escape"), vec![ListProblem::BadId]);
        assert_eq!(problem("Upper"), vec![ListProblem::BadId]);
        assert_eq!(
            problem("absent"),
            vec![ListProblem::Duplicate, ListProblem::Missing]
        );
        assert_eq!(problem("nothing"), vec![ListProblem::NoRules]);
        assert_eq!(problem("oversized"), vec![ListProblem::TooLarge]);
        assert_eq!(problem("broken"), vec![ListProblem::Missing]);
        let custom: Vec<&Chunk> = built
            .chunks
            .iter()
            .filter(|c| c.list_id == "custom")
            .collect();
        assert_eq!(custom.len(), 1);
        assert!(custom[0].json.contains("ads"));
        assert!(custom[0].json.contains("ignore-previous-rules"));
        assert!(serde_json::from_str::<serde_json::Value>(&custom[0].json).is_ok());
        assert_eq!(
            build(None, &[bundled("ads")]).skipped,
            vec![("ads".into(), ListProblem::Missing)]
        );
        let many: Vec<PhoneList> = (0..(MOST_LISTS + 2))
            .map(|n| bundled(&format!("l{n}")))
            .collect();
        assert_eq!(
            build(None, &many)
                .skipped
                .iter()
                .filter(|(_, p)| *p == ListProblem::TooMany)
                .count(),
            2
        );
    }
}
