use engine::EngineResult;
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use state::history::{HistoryEntry, MAX_ENTRIES};
use state::omnibox::safety::clean_title;

use super::is_web_page_url;

#[derive(Deserialize)]
struct WireHistoryReply {
    #[serde(deserialize_with = "history_entries")]
    entries: Vec<HistoryEntry>,
}

fn history_entries<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<HistoryEntry>, D::Error> {
    struct Entries;

    impl<'de> Visitor<'de> for Entries {
        type Value = Vec<HistoryEntry>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an array of history rows")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut rows: A) -> Result<Self::Value, A::Error> {
            let mut entries = Vec::new();
            for _ in 0..MAX_ENTRIES {
                let Some(row) = rows.next_element::<WireHistoryRow>()? else {
                    return Ok(entries);
                };
                if let Some(entry) = row.into_entry() {
                    entries.push(entry);
                }
            }
            while rows.next_element::<IgnoredAny>()?.is_some() {}
            Ok(entries)
        }
    }

    deserializer.deserialize_seq(Entries)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WireHistoryRow {
    u: String,
    t: String,
    n: Option<u64>,
    v: Vec<f64>,
}

impl WireHistoryRow {
    fn into_entry(self) -> Option<HistoryEntry> {
        if self.u.is_empty() || !is_web_page_url(&self.u) {
            return None;
        }
        let visit_times: Vec<i64> = self
            .v
            .into_iter()
            .filter(|at| at.is_finite() && *at > 0.0)
            .map(|at| at as i64)
            .collect();
        let mut entry = HistoryEntry {
            url: self.u,
            title: clean_title(&self.t),
            favicon: None,
            visits: self.n.map_or(visit_times.len() as u32, |n| {
                n.min(u64::from(u32::MAX)) as u32
            }),
            last_visit: visit_times.last().copied().unwrap_or(0),
            visit_times,
            earlier_visit: None,
        };
        entry.keep_newest_visits();
        Some(entry)
    }
}

pub fn engine_entries(answer: &Value) -> Vec<HistoryEntry> {
    answer
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_ENTRIES)
        .filter_map(|row| {
            WireHistoryRow {
                u: row.get("u")?.as_str()?.to_owned(),
                t: row
                    .get("t")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                n: row.get("n").and_then(Value::as_u64),
                v: row
                    .get("v")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_f64)
                    .collect(),
            }
            .into_entry()
        })
        .collect()
}

pub(super) fn decode_history_bytes(raw: &[u8]) -> EngineResult<Vec<HistoryEntry>> {
    if let Ok(reply) = serde_json::from_slice::<WireHistoryReply>(raw) {
        return Ok(reply.entries);
    }
    let text = String::from_utf8_lossy(raw);
    if matches!(text, std::borrow::Cow::Owned(_))
        && let Ok(reply) = serde_json::from_str::<WireHistoryReply>(&text)
    {
        return Ok(reply.entries);
    }
    engine::services::parse_service_reply("ac_history_query", Some(&text))
        .map(|answer| engine_entries(&answer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::EngineError;
    use serde_json::json;
    use state::history::MAX_VISIT_TIMES;

    #[test]
    fn engine_rows_become_history_entries() {
        let answer = json!({ "entries": [
            { "u": "https://a.example/", "t": "A", "n": 3, "v": [10, 20, 30] },
            { "u": "chrome://settings", "t": "Settings", "n": 1, "v": [5] },
            { "u": "file:///tmp/x.html", "t": "", "n": 1, "v": [7] },
            { "t": "no url" }
        ]});
        let entries = engine_entries(&answer);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].last_visit, 30);
        assert_eq!(entries[0].visits, 3);
        assert!(engine_entries(&json!({})).is_empty());
        assert!(decode_history_bytes(b"{}").unwrap().is_empty());
    }

    #[test]
    fn typed_history_matches_existing_rows_and_service_errors() {
        let answer = json!({"entries": [
            {"u":"https://a.example", "t":"A", "n":u64::MAX, "v":[0,-1,1.5,20]},
            {"u":"https://b.example", "v":(0..70).collect::<Vec<_>>()},
            {"u":"chrome://settings"}, {}
        ]});
        let entries = decode_history_bytes(answer.to_string().as_bytes()).unwrap();
        assert_eq!(entries, engine_entries(&answer));
        assert_eq!(entries[0].visits, u32::MAX);
        assert_eq!(entries[0].visit_times, [1, 20]);
        assert_eq!(entries[1].visit_times.len(), MAX_VISIT_TIMES);
        let mixed =
            json!({"entries":[null, {"u":"https://a.example", "t":1, "v":[3, null, "4", 5]}]});
        assert_eq!(
            decode_history_bytes(mixed.to_string().as_bytes()).unwrap()[0].visit_times,
            [3, 5]
        );
        assert!(matches!(
            decode_history_bytes(br#"{"error":"no history"}"#),
            Err(EngineError::Service { .. })
        ));
        assert!(matches!(
            decode_history_bytes(b"{"),
            Err(EngineError::BadReply(_))
        ));
    }

    #[test]
    fn the_history_limit_counts_wire_rows_and_still_validates_the_tail() {
        let mut raw = String::from(r#"{"entries":["#);
        raw.push_str(&"{},".repeat(MAX_ENTRIES - 1));
        raw.push_str(r#"{"u":"https://last.example/"},{"u":"https://past.example/"},null]}"#);
        let entries = serde_json::from_slice::<WireHistoryReply>(raw.as_bytes())
            .unwrap()
            .entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].url, "https://last.example/");
        raw.push('!');
        assert!(matches!(
            decode_history_bytes(raw.as_bytes()),
            Err(EngineError::BadReply(_))
        ));
    }

    #[test]
    fn lossy_history_titles_keep_typed_and_mixed_reply_behavior() {
        let raw = b"{\"error\":\"ignored\",\"entries\":[{\"u\":\"https://a.example/\",\"t\":\"a\xffb\"}]}";
        assert_eq!(decode_history_bytes(raw).unwrap()[0].title, "a�b");
        let mixed = b"{\"entries\":[null,{\"u\":\"https://a.example/\",\"t\":\"a\xffb\"}]}";
        assert_eq!(decode_history_bytes(mixed).unwrap()[0].title, "a�b");
        assert!(matches!(
            decode_history_bytes(br#"{"error":"unknown call"}"#),
            Err(EngineError::MissingService(_))
        ));
    }
}
