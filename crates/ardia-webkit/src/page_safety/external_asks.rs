use super::{HashMap, PendingExternal};

fn external_sequence(id: &str) -> u64 {
    id.strip_prefix("wk-external-")
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX)
}

pub(super) fn remember_external(
    pending: &mut HashMap<String, PendingExternal>,
    id: String,
    entry: PendingExternal,
) -> Option<String> {
    let oldest = if pending.len() >= 50 {
        pending
            .keys()
            .min_by_key(|known| external_sequence(known))
            .cloned()
    } else {
        None
    };
    if let Some(oldest) = &oldest {
        pending.remove(oldest);
    }
    pending.insert(id, entry);
    oldest
}

#[cfg(test)]
mod external_ask_tests {
    use super::*;

    fn pending_entry() -> PendingExternal {
        PendingExternal {
            url: "https://zoom.us/j/1".to_owned(),
            rememberable: None,
            from: None,
            delegate: 0,
        }
    }

    #[test]
    fn a_full_queue_drops_only_its_oldest_external_ask() {
        let mut pending = HashMap::new();
        for n in 1..=50 {
            remember_external(&mut pending, format!("wk-external-{n}"), pending_entry());
        }
        let dropped = remember_external(&mut pending, "wk-external-51".to_owned(), pending_entry());
        assert_eq!(dropped, Some("wk-external-1".to_owned()));
        assert_eq!(pending.len(), 50);
        assert!(pending.contains_key("wk-external-2"));
        assert!(pending.contains_key("wk-external-51"));
    }
}
