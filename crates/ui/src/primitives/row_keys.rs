use std::collections::HashMap;

pub fn row_keys(names: &[String]) -> Vec<String> {
    let mut totals: HashMap<&str, usize> = HashMap::new();
    for name in names {
        *totals.entry(name).or_default() += 1;
    }
    let mut copies: HashMap<&str, usize> = HashMap::new();
    names
        .iter()
        .map(|name| {
            let copy = copies.entry(name).or_default();
            *copy += 1;
            format!("{copy}/{}:{name}", totals[name.as_str()])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(names: &[&str]) -> Vec<String> {
        row_keys(
            &names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn a_key_follows_its_name_through_every_order_and_removal() {
        let all = ["a", "b", "1/1:a", ""];
        let known = keys(&all);
        for subset in 0..1usize << all.len() {
            let mut left: Vec<&str> = (0..all.len())
                .filter(|at| subset & (1 << at) != 0)
                .map(|at| all[at])
                .collect();
            for _ in 0..left.len() {
                left.rotate_left(1);
                for (name, key) in left.iter().zip(keys(&left)) {
                    let at = all.iter().position(|known| known == name).expect("a name");
                    assert_eq!(key, known[at]);
                }
            }
        }
    }

    #[test]
    fn copies_of_a_name_never_pass_a_key_on_when_one_leaves() {
        for count in 2..6 {
            let before = keys(&vec!["pad"; count]);
            let after = keys(&vec!["pad"; count - 1]);
            assert!(before.iter().all(|key| !after.contains(key)));
            for (at, key) in before.iter().enumerate() {
                assert!(!before[..at].contains(key));
            }
        }
    }
}
