use engine::EngineResult;
use serde::Deserialize;
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use state::history::{HistoryEntry, MAX_ENTRIES};
use state::omnibox::safety::clean_title;
use sync::adapters::history::is_web_page_url;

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

struct StreamedEntries<const LIMIT: usize>(Vec<HistoryEntry>);

impl<'de, const LIMIT: usize> Deserialize<'de> for StreamedEntries<LIMIT> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SeqVisitor<const LIMIT: usize>;

        impl<'de, const LIMIT: usize> Visitor<'de> for SeqVisitor<LIMIT> {
            type Value = StreamedEntries<LIMIT>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a sequence of history rows")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let hint = seq.size_hint().unwrap_or(0).min(LIMIT);
                let mut entries = Vec::with_capacity(hint);
                let mut seen = 0usize;
                while seen < LIMIT {
                    let Some(row) = seq.next_element::<WireHistoryRow>()? else {
                        return Ok(StreamedEntries(entries));
                    };
                    seen += 1;
                    if let Some(entry) = row.into_entry() {
                        entries.push(entry);
                    }
                }
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(StreamedEntries(entries))
            }
        }

        deserializer.deserialize_seq(SeqVisitor::<LIMIT>)
    }
}

struct StreamedHistoryReply<const LIMIT: usize>(Vec<HistoryEntry>);

impl<'de, const LIMIT: usize> Deserialize<'de> for StreamedHistoryReply<LIMIT> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ReplyVisitor<const LIMIT: usize>;

        impl<'de, const LIMIT: usize> Visitor<'de> for ReplyVisitor<LIMIT> {
            type Value = StreamedHistoryReply<LIMIT>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a history reply object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut entries = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "entries" => {
                            let parsed: StreamedEntries<LIMIT> = map.next_value()?;
                            entries = Some(parsed.0);
                        }
                        _ => {
                            let _: IgnoredAny = map.next_value()?;
                        }
                    }
                }
                entries
                    .map(StreamedHistoryReply)
                    .ok_or_else(|| de::Error::missing_field("entries"))
            }
        }

        deserializer.deserialize_map(ReplyVisitor::<LIMIT>)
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
    match serde_json::from_slice::<StreamedHistoryReply<MAX_ENTRIES>>(raw) {
        Ok(reply) => Ok(reply.0),
        Err(_) => {
            let text = String::from_utf8_lossy(raw);
            engine::services::parse_service_reply("ac_history_query", Some(&text))
                .map(|answer| engine_entries(&answer))
        }
    }
}

#[cfg(test)]
pub(super) fn decode_history(raw: &str) -> EngineResult<Vec<HistoryEntry>> {
    decode_history_bytes(raw.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn streamed_decode_caps_collected_rows_and_skips_overflow_without_dropping_validity() {
        let payload = json!({
            "entries": [
                {"u": "https://one.example/", "t": "One", "v": [10]},
                {"u": "https://two.example/", "t": "Two", "v": [20]},
                {"u": "https://three.example/", "t": "Three", "v": [30]},
                {"u": "https://four.example/", "t": "Four", "v": [40]}
            ]
        })
        .to_string();
        let StreamedHistoryReply(entries) =
            serde_json::from_slice::<StreamedHistoryReply<2>>(payload.as_bytes()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://one.example/");
        assert_eq!(entries[1].url, "https://two.example/");
    }

    #[test]
    fn streamed_decode_preserves_service_error_and_fallback_paths() {
        let err = decode_history_bytes(br#"{"error":"no history"}"#);
        assert!(matches!(err, Err(engine::EngineError::Service { .. })));
        let empty = decode_history_bytes(b"{}").unwrap();
        assert!(empty.is_empty());
    }
}
