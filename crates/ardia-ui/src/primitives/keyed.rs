use std::collections::HashMap;

pub fn with_slot<V: Default, R>(
    map: &mut HashMap<String, V>,
    key: &str,
    f: impl FnOnce(&mut V) -> R,
) -> R {
    if let Some(value) = map.get_mut(key) {
        return f(value);
    }
    f(map.entry(key.to_owned()).or_default())
}

pub fn with_slot_or<V, R>(
    map: &mut HashMap<String, V>,
    key: &str,
    make: impl FnOnce() -> V,
    f: impl FnOnce(&mut V) -> R,
) -> R {
    if let Some(value) = map.get_mut(key) {
        return f(value);
    }
    f(map.entry(key.to_owned()).or_insert_with(make))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_key_is_made_once_and_then_found() {
        let mut map: HashMap<String, u32> = HashMap::new();
        with_slot(&mut map, "w1", |value| *value += 1);
        with_slot(&mut map, "w1", |value| *value += 1);
        assert_eq!(map.get("w1"), Some(&2));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn a_found_key_does_not_run_the_maker() {
        let mut map: HashMap<String, u32> = HashMap::from([("w1".to_owned(), 7)]);
        let seen = with_slot_or(&mut map, "w1", || panic!("made again"), |value| *value);
        assert_eq!(seen, 7);
    }
}
