use super::parts::tests::{
    Apply, Device, NOW, Shelf, files, order_of, round_at, split_into, splits,
};
use super::*;

const ROUND: Millis = 15_000;
const DAY: Millis = 86_400_000;

fn joined() -> Device {
    let mut device = Device::new();
    device.state.joined = true;
    device
}

fn without_interruption(files: &[(String, String)], away: &[bool], id: &str) -> Device {
    let mut device = joined();
    let shelf = Shelf::whole(files);
    for is_away in away {
        shelf
            .away
            .replace(is_away.then(|| id.to_owned()).into_iter().collect());
        assert!(round_at(&mut device, &shelf, NOW).0);
    }
    device
}

#[test]
fn a_file_the_cloud_takes_back_between_the_two_reads_holds_back_every_change() {
    let files = files();
    let order = order_of(&Device::new(), &files);
    let whole = round_at(&mut joined(), &Shelf::whole(&files), NOW).1;
    let [(wanted, wanted_keys)] = whole.as_slice() else {
        panic!("{whole:?}")
    };
    let mut tried = 0;
    for id in &order {
        for later in 0..8_u32 {
            let away = [0, 1, 2].map(|round| later >> round & 1 == 1);
            let mut rounds = away.to_vec();
            rounds.push(false);
            let control = without_interruption(&files, &rounds, id);
            for parts in splits(&order) {
                let case = format!("{id} away {away:?} of {parts:?}");
                let shelf = split_into(&files, &parts);
                shelf.leaves.set(Some(id.clone()));
                let mut device = joined();
                assert_eq!(
                    round_at(&mut device, &shelf, NOW),
                    (false, vec![]),
                    "{case}"
                );
                assert!(device.state.records.is_empty(), "{case}");

                let mut applied: Vec<Apply> = Vec::new();
                let mut back = false;
                for (n, is_away) in rounds.iter().enumerate() {
                    shelf
                        .away
                        .replace(is_away.then(|| id.clone()).into_iter().collect());
                    let at = NOW + ROUND * (n as Millis + 1);
                    let (done, new) = round_at(&mut device, &shelf, at);
                    assert!(done, "{case}");
                    back |= !is_away;
                    assert_eq!(new.is_empty(), !back || !applied.is_empty(), "{case}");
                    assert_eq!(device.state.waits_for_lost_files(), !back, "{case}");
                    applied.extend(new);
                }
                let [(visible, keys)] = applied.as_slice() else {
                    panic!("{case}: {applied:?}")
                };
                assert_eq!(device.state, control.state, "{case}");
                assert_eq!(device.state.files, control.state.files, "{case}");
                assert!(device.state.unapplied.is_empty(), "{case}");
                if !away[0] {
                    assert_eq!((visible, keys), (wanted, wanted_keys), "{case}");
                }
                tried += 1;
            }
        }
    }
    assert_eq!(tried, 7 * 8 * 64);
}

#[test]
fn a_lost_file_holds_back_changes_for_a_day_at_most_and_other_waiting_files_never_do() {
    let files = files();
    let order = order_of(&Device::new(), &files);
    let id = &order[3];
    let shelf = split_into(&files, &splits(&order)[63]);
    shelf.leaves.set(Some(id.clone()));
    let mut device = joined();
    assert!(!round_at(&mut device, &shelf, NOW).0);
    for at in [ROUND, DAY / 2, DAY] {
        assert_eq!(round_at(&mut device, &shelf, NOW + at), (true, vec![]));
    }
    assert!(!device.state.unapplied.is_empty());
    let (done, applied) = round_at(&mut device, &shelf, NOW + DAY + 1);
    assert_eq!((done, applied.len()), (true, 1));
    assert!(device.state.unapplied.is_empty());

    let ordinary = Shelf::whole(&files);
    ordinary.away.borrow_mut().insert(id.clone());
    let (done, applied) = round_at(&mut joined(), &ordinary, NOW);
    assert_eq!((done, applied.len()), (true, 1));
}

#[test]
fn a_backlog_that_is_interrupted_again_and_again_is_read_at_once() {
    let files = files();
    let whole = round_at(&mut joined(), &Shelf::whole(&files), NOW).1;
    let order = order_of(&Device::new(), &files);
    for parts in splits(&order) {
        let shelf = split_into(&files, &parts);
        shelf.never_twice.set(true);
        let mut device = joined();
        for round in 0..MOST_INTERRUPTIONS {
            let at = NOW + ROUND * Millis::from(round);
            assert_eq!(round_at(&mut device, &shelf, at), (false, vec![]));
            assert!(device.state.records.is_empty());
        }
        let at = NOW + ROUND * Millis::from(MOST_INTERRUPTIONS);
        assert_eq!(round_at(&mut device, &shelf, at), (true, whole.clone()));
        assert!(!device.state.waits_for_lost_files());
    }
}
