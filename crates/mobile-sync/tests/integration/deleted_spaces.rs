#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::common::{Actor, Entry, Folder, ReplayHost, START};
use mobile_sync::companion::{
    Companion, CycleInput, CycleOutput, DeletedSpace, LoadInput, SpaceReceipts,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const PHONE: &str = "phoneaaaaaaaaaaaaaaaaaaaaa";
const DESK: &str = "deskaaaaaaaaaaaaaaaaaaaaaa";
const LAPTOP: &str = "laptopaaaaaaaaaaaaaaaaaaaa";
const TOWER: &str = "toweraaaaaaaaaaaaaaaaaaaaa";
const HOME: &str = "homeaaaaaaaaaaaaaaaaaaaaaa";
const WORK: &str = "workaaaaaaaaaaaaaaaaaaaaaa";
const NOTHING: [&str; 0] = [];
const WORK_PAGE: &str = "https://work-secret.example/";

fn stamp(tick: usize, device: &str) -> String {
    format!("0muorpc{tick:02}.0000.{device}")
}

const SCOPES: [&str; 2] = ["app", "spaces"];

fn log<'a>(
    scope: &'a str,
    device: &str,
    seq: usize,
    tick: usize,
    values: &[(String, Value)],
) -> (&'a str, String) {
    let ops: Vec<Value> = values
        .iter()
        .filter(|(k, _)| k.starts_with("spaces:") == (scope == "spaces"))
        .map(|(k, v)| json!({ "k": k, "h": stamp(tick, device), "v": v }))
        .collect();
    let file =
        json!({ "v": 1, "kind": "log", "device": device, "seq": seq, "at": START, "ops": ops });
    (scope, file.to_string())
}

fn device(id: &str, value: Value) -> (String, Value) {
    (format!("dev:{id}"), value)
}

fn current(id: &str) -> (String, Value) {
    device(id, json!({ "n": "Computer", "k": "mac", "c": id }))
}

fn has(id: &str, spaces: &[&str]) -> (String, Value) {
    said(id, spaces, None, &[])
}

fn said(id: &str, held: &[&str], deleted_at: Option<u32>, others: &[&str]) -> (String, Value) {
    let deleted = deleted_at.map_or(json!({}), |at| json!({ WORK: at }));
    (
        format!("spaces:{id}"),
        json!({ "h": held, "g": deleted, "o": others }),
    )
}

fn space(id: &str, default: bool) -> (String, Value) {
    let mut record = json!({ "n": id, "c": "blue", "i": null });
    if default {
        record["d"] = Value::Bool(true);
    }
    (format!("prof:{id}"), record)
}

struct Phone {
    folder: Rc<RefCell<Folder>>,
    actor: Rc<RefCell<Actor>>,
    companion: Companion,
    now: i64,
    receipts: SpaceReceipts,
}

impl Phone {
    fn new() -> Self {
        let mut phone = Phone {
            folder: Rc::new(RefCell::new(Folder {
                chain: true,
                now: START,
                ..Folder::default()
            })),
            actor: Rc::new(RefCell::new(Actor::default())),
            companion: Companion::new(),
            now: START + 1000,
            receipts: SpaceReceipts::new(),
        };
        let fresh = json!({ "device": PHONE, "fresh": true });
        phone.load(&fresh);
        phone
    }

    fn host(&self) -> ReplayHost {
        ReplayHost {
            folder: Rc::clone(&self.folder),
            actor: Rc::clone(&self.actor),
            fail_write: None,
            fail_save: false,
        }
    }

    fn load(&mut self, input: &Value) {
        let input: LoadInput = serde_json::from_value(input.clone()).unwrap();
        let host = self.host();
        self.companion.load(input, &host, self.now).unwrap();
    }

    fn restart(&mut self) {
        let state: Value = {
            let actor = self.actor.borrow();
            serde_json::from_str(actor.state_json.as_ref().unwrap()).unwrap()
        };
        self.companion = Companion::new();
        self.load(&json!({ "device": PHONE, "state": state }));
    }

    fn receive(&self, (scope, payload): &(&str, String)) {
        self.folder.borrow_mut().add(scope, payload);
    }

    fn receive_all(&self, device: &str, seq: usize, tick: usize, values: &[(String, Value)]) {
        for scope in SCOPES {
            self.receive(&log(scope, device, seq, tick, values));
        }
    }

    fn receive_damaged(&self, scope: &str) {
        let mut folder = self.folder.borrow_mut();
        let entry = Entry {
            payload: String::new(),
            partial: true,
        };
        let files = folder.scopes.entry(scope.to_owned()).or_default();
        files.insert("damagedaaaaaaaaaaaaaaaaaaa".to_owned(), entry);
    }

    fn cycle(&mut self) -> CycleOutput {
        self.now += 1000;
        #[expect(clippy::cast_precision_loss, reason = "test times are small")]
        let input: CycleInput = serde_json::from_value(json!({
            "name": "iPhone",
            "tabs": [{ "u": WORK_PAGE, "t": "Work", "at": self.now as f64, "p": WORK }],
            "visits": [{ "u": WORK_PAGE, "t": "Work", "vt": [START as f64], "p": WORK }],
        }))
        .unwrap();
        let host = self.host();
        self.companion.set_space_receipts(self.receipts.clone());
        let out = self.companion.cycle(&input, &host, self.now).unwrap();
        for kept in &out.kept_receipts {
            self.keep(kept);
        }
        out
    }

    fn keep(&mut self, space: &DeletedSpace) {
        let (id, receipt) = (space.space_id.clone(), space.receipt.clone());
        assert_eq!(self.receipts.insert(id, receipt), space.before);
    }

    fn told_to_clear(&mut self) -> Vec<String> {
        let deleted = self.cycle().deleted_spaces.into_iter();
        deleted.map(|space| space.space_id).collect()
    }

    fn clears(&mut self) -> usize {
        let deleted = self.cycle().deleted_spaces;
        for space in &deleted {
            self.keep(space);
        }
        deleted.len()
    }

    fn starts_over(&mut self, start: Start) {
        match start {
            Start::Restart => self.restart(),
            Start::OtherFolder => {
                let (host, folder) = (self.host(), Some("moved".to_owned()));
                let changed = self.companion.change_folder(folder, &host, self.now);
                assert!(changed.unwrap().saved);
            }
            Start::Fresh => {
                self.companion = Companion::new();
                self.load(&json!({ "device": PHONE, "fresh": true }));
            }
        }
    }

    fn lists_work(&mut self) -> bool {
        let view = self.companion.view().unwrap();
        view.profiles.iter().any(|p| p.sync_id == WORK)
    }

    fn told_home_about_work(&self) -> bool {
        let folder = self.folder.borrow();
        folder
            .entries()
            .iter()
            .any(|((scope, _), entry)| scope.contains(HOME) && entry.payload.contains(WORK_PAGE))
    }
}

#[derive(Clone, Copy, Debug)]
enum Start {
    Restart,
    OtherFolder,
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Other {
    NeverSeen,
    HasIt,
    HasNot,
    TooOldToSay,
    WentBackToAnOldVersion,
    StillJoining,
    LeftWithIt,
    LeftWithoutIt,
    ForgottenWithIt,
    LeftOnAnOldVersion,
    LeftBeforeAnyUpdate,
    PhoneThatLeft,
}

const OTHERS: [Other; 12] = [
    Other::NeverSeen,
    Other::HasIt,
    Other::HasNot,
    Other::TooOldToSay,
    Other::WentBackToAnOldVersion,
    Other::StillJoining,
    Other::LeftWithIt,
    Other::LeftWithoutIt,
    Other::ForgottenWithIt,
    Other::LeftOnAnOldVersion,
    Other::LeftBeforeAnyUpdate,
    Other::PhoneThatLeft,
];

impl Other {
    fn records(self, id: &str) -> Vec<(String, Value)> {
        let old = device(id, json!({ "n": "Old", "k": "mac", "o": [HOME] }));
        let left = device(id, Value::Null);
        match self {
            Self::NeverSeen => Vec::new(),
            Self::HasIt => vec![current(id), has(id, &[HOME, WORK])],
            Self::HasNot => vec![current(id), has(id, &[HOME])],
            Self::TooOldToSay => vec![old],
            Self::WentBackToAnOldVersion => vec![old, has(id, &[HOME])],
            Self::StillJoining => vec![
                current(id),
                (format!("spaces:{id}"), json!({ "g": {}, "o": [] })),
            ],
            Self::LeftWithIt => vec![left, has(id, &[HOME, WORK])],
            Self::LeftWithoutIt => vec![left, has(id, &[HOME])],
            Self::ForgottenWithIt => vec![has(id, &[HOME, WORK])],
            Self::LeftOnAnOldVersion => vec![left, (format!("spaces:{id}"), json!({}))],
            Self::LeftBeforeAnyUpdate => vec![left],
            Self::PhoneThatLeft => vec![left, has(id, &[])],
        }
    }

    fn surely_without(self) -> bool {
        matches!(
            self,
            Self::NeverSeen | Self::HasNot | Self::LeftWithoutIt | Self::PhoneThatLeft
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Nothing,
    Deleted,
    HasItAgain,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Arrived {
    Everything,
    OneFileUnreadable(&'static str),
    OneFileMissing(&'static str),
    OneFileRefused(&'static str),
    OneComputerMissing,
}

#[test]
fn a_space_is_deleted_only_when_a_computer_said_so_and_every_other_one_surely_lacks_it() {
    let mut accepted = 0;
    for laptop in OTHERS {
        for tower in OTHERS {
            for desk in [Said::Nothing, Said::Deleted, Said::HasItAgain] {
                for arrived in [
                    Arrived::Everything,
                    Arrived::OneFileUnreadable("app"),
                    Arrived::OneFileUnreadable("spaces"),
                    Arrived::OneFileMissing("app"),
                    Arrived::OneFileMissing("spaces"),
                    Arrived::OneFileRefused("app"),
                    Arrived::OneFileRefused("spaces"),
                    Arrived::OneComputerMissing,
                ] {
                    let mut phone = Phone::new();
                    let others: &[&str] = match arrived {
                        Arrived::OneComputerMissing => &["notarrivedaaaaaaaaaaaaaaaa"],
                        _ => &[],
                    };
                    let mut values = vec![space(HOME, true), space(WORK, false), current(DESK)];
                    values.push(match desk {
                        Said::Nothing => said(DESK, &[HOME], None, others),
                        Said::Deleted => said(DESK, &[HOME], Some(10), others),
                        Said::HasItAgain => said(DESK, &[HOME, WORK], Some(10), others),
                    });
                    values.extend(laptop.records(LAPTOP));
                    values.extend(tower.records(TOWER));
                    phone.receive_all(DESK, 1, 10, &values);
                    match arrived {
                        Arrived::OneFileUnreadable(scope) => phone.receive_damaged(scope),
                        Arrived::OneFileMissing(scope) => {
                            phone.receive(&log(scope, DESK, 3, 12, &[]));
                        }
                        Arrived::OneFileRefused(scope) => {
                            let update = [current(DESK), has(DESK, &[HOME, WORK])];
                            let (scope, file) = log(scope, DESK, 2, 12, &update);
                            phone.receive(&(scope, file.replace(&stamp(12, DESK), "invalid")));
                        }
                        Arrived::Everything | Arrived::OneComputerMissing => {}
                    }
                    let told = phone.told_to_clear();
                    let case = format!("{laptop:?} {tower:?} {desk:?} {arrived:?}");
                    let should = desk == Said::Deleted
                        && arrived == Arrived::Everything
                        && laptop.surely_without()
                        && tower.surely_without();
                    let expected = if should { &[WORK][..] } else { &[] };
                    assert_eq!(told, expected, "{case}");
                    assert_eq!(phone.lists_work(), !should, "{case}");
                    assert!(!phone.told_home_about_work(), "{case}");
                    accepted += usize::from(should);
                }
            }
        }
    }
    assert_eq!(accepted, 16);
}

const LAPTOPS_NAME: usize = 3;

fn orders(of: usize) -> Vec<Vec<usize>> {
    if of == 0 {
        return vec![Vec::new()];
    }
    orders(of - 1)
        .into_iter()
        .flat_map(|order| {
            (0..of).map(move |at| {
                let mut order = order.clone();
                order.insert(at, of - 1);
                order
            })
        })
        .collect()
}

#[test]
fn nothing_is_deleted_in_any_order_of_arrival_until_the_last_computer_deleted_it_too() {
    let both = [HOME, WORK];
    let desk = [
        space(HOME, true),
        space(WORK, false),
        current(DESK),
        has(DESK, &both),
    ];
    let laptop = [current(LAPTOP), has(LAPTOP, &both)];
    let files = [
        log("app", DESK, 1, 10, &desk),
        log("spaces", DESK, 1, 10, &desk),
        log(
            "spaces",
            DESK,
            2,
            20,
            &[said(DESK, &[HOME], Some(20), &[LAPTOP])],
        ),
        log("app", LAPTOP, 1, 11, &laptop),
        log("spaces", LAPTOP, 1, 11, &laptop),
        log(
            "spaces",
            LAPTOP,
            2,
            30,
            &[said(LAPTOP, &[HOME], Some(30), &[DESK])],
        ),
    ];
    for order in orders(files.len()) {
        for restarts in [false, true] {
            let mut phone = Phone::new();
            for (arrived, file) in order.iter().enumerate() {
                phone.receive(&files[*file]);
                phone.receive(&files[*file]);
                let told = phone.told_to_clear();
                if restarts {
                    phone.restart();
                }
                let needed = (0..files.len()).filter(|file| *file != LAPTOPS_NAME);
                let complete = needed
                    .into_iter()
                    .all(|file| order[..=arrived].contains(&file));
                let expected = if complete { &[WORK][..] } else { &[] };
                assert_eq!(told, expected, "{order:?} {arrived}");
                assert!(!phone.told_home_about_work(), "{order:?} {arrived}");
            }
            assert!(!phone.lists_work());
        }
    }
}

fn phone_told_of_the_deletion() -> Phone {
    let phone = Phone::new();
    let values = [
        space(HOME, true),
        space(WORK, false),
        current(DESK),
        said(DESK, &[HOME], Some(10), &[]),
    ];
    phone.receive_all(DESK, 1, 10, &values);
    phone
}

#[test]
fn a_deletion_is_repeated_until_it_is_done_and_then_stays_done() {
    let mut phone = phone_told_of_the_deletion();
    for _ in 0..2 {
        assert_eq!(phone.told_to_clear(), [WORK]);
        phone.restart();
    }
    phone.folder.borrow_mut().chain = false;
    assert_eq!(phone.told_to_clear(), NOTHING);
    assert!(!phone.lists_work());
    phone.folder.borrow_mut().chain = true;
    assert_eq!(phone.clears(), 1);
    let joining = [
        current(LAPTOP),
        (format!("spaces:{LAPTOP}"), json!({ "g": {}, "o": [] })),
        device(TOWER, json!({ "n": "Old", "k": "mac" })),
    ];
    let news = [
        (LAPTOP, 1, joining.to_vec()),
        (LAPTOP, 2, vec![has(LAPTOP, &[HOME])]),
        (DESK, 2, vec![device(DESK, Value::Null)]),
        (TOWER, 2, vec![current(TOWER), has(TOWER, &[HOME])]),
        (
            LAPTOP,
            3,
            vec![said("copyaaaaaaaaaaaaaaaaaaaaaa", &[HOME], Some(10), &[])],
        ),
    ];
    for (tick, (from, seq, values)) in news.into_iter().enumerate() {
        phone.receive_all(from, seq, 20 + tick, &values);
        assert_eq!(phone.told_to_clear(), NOTHING);
        assert!(!phone.lists_work());
        phone.restart();
    }
}

#[test]
fn a_deletion_that_was_not_carried_out_yet_waits_when_a_new_computer_may_have_the_space() {
    let mut phone = phone_told_of_the_deletion();
    assert_eq!(phone.told_to_clear(), [WORK]);
    phone.restart();
    let joining = (format!("spaces:{LAPTOP}"), json!({}));
    phone.receive_all(LAPTOP, 1, 20, &[current(LAPTOP), joining]);
    assert_eq!(phone.told_to_clear(), NOTHING);
    assert!(phone.lists_work());
    phone.receive_all(LAPTOP, 2, 21, &[has(LAPTOP, &[HOME])]);
    assert_eq!(phone.told_to_clear(), [WORK]);
}

#[test]
fn a_space_that_comes_back_is_listed_again_and_can_be_deleted_again() {
    let mut phone = phone_told_of_the_deletion();
    assert_eq!(phone.clears(), 1);
    let added = [current(LAPTOP), has(LAPTOP, &[HOME, WORK])];
    phone.receive_all(LAPTOP, 1, 20, &added);
    assert_eq!(phone.told_to_clear(), NOTHING);
    assert!(phone.lists_work());
    let deleted = said(LAPTOP, &[HOME], Some(30), &[DESK]);
    phone.receive_all(LAPTOP, 2, 30, &[deleted]);
    assert_eq!(phone.told_to_clear(), [WORK]);
}

#[test]
fn a_newer_deletion_by_a_known_computer_counts_even_if_the_phone_missed_the_return() {
    for computer in [DESK, LAPTOP] {
        let last = if computer == DESK { 10 } else { 20 };
        for at in [last - 1, last, last + 1] {
            let mut phone = phone_told_of_the_deletion();
            assert_eq!(phone.clears(), 1);
            phone.receive_all(
                LAPTOP,
                1,
                20,
                &[current(LAPTOP), said(LAPTOP, &[HOME], Some(20), &[])],
            );
            assert_eq!(phone.told_to_clear(), NOTHING);
            phone.restart();
            phone.receive_all(computer, 2, 30, &[said(computer, &[HOME], Some(at), &[])]);
            assert_eq!(phone.clears(), usize::from(at > last));
            assert_eq!(phone.told_to_clear(), NOTHING);
        }
    }
}

#[test]
fn a_newer_deletion_waits_for_missing_files_before_repeating_the_clear() {
    let mut phone = phone_told_of_the_deletion();
    assert_eq!(phone.clears(), 1);
    phone.receive_all(DESK, 3, 30, &[said(DESK, &[HOME], Some(30), &[])]);
    for _ in 0..2 {
        assert_eq!(phone.told_to_clear(), NOTHING);
        assert!(!phone.told_home_about_work());
        assert!(!phone.lists_work());
        phone.restart();
    }
    phone.receive_all(DESK, 2, 20, &[]);
    assert_eq!(phone.told_to_clear(), [WORK]);
}

#[test]
fn a_computer_that_has_the_space_brings_it_back_while_files_are_missing() {
    let mut phone = phone_told_of_the_deletion();
    assert_eq!(phone.clears(), 1);
    let has_it = [current(LAPTOP), has(LAPTOP, &[HOME, WORK])];
    phone.receive_all(LAPTOP, 2, 20, &has_it);
    assert_eq!(phone.told_to_clear(), NOTHING);
    assert!(phone.lists_work());
}

#[test]
fn a_finished_deletion_is_remembered_when_sync_starts_over() {
    for start in [Start::Restart, Start::OtherFolder, Start::Fresh] {
        for returns_on in [DESK, LAPTOP, TOWER] {
            let mut phone = phone_told_of_the_deletion();
            assert_eq!(phone.clears(), 1);
            let moved = said(LAPTOP, &[HOME], Some(10), &[DESK]);
            phone.receive_all(LAPTOP, 1, 20, &[current(LAPTOP), moved]);
            phone.receive_all(DESK, 3, 30, &[]);
            phone.starts_over(start);
            for _ in 0..2 {
                assert_eq!(phone.told_to_clear(), NOTHING, "{start:?}");
                assert!(!phone.lists_work(), "{start:?}");
            }
            phone.receive_all(DESK, 2, 25, &[]);
            assert_eq!(phone.told_to_clear(), NOTHING, "{start:?}");
            assert!(!phone.lists_work(), "{start:?}");

            let seq = [(DESK, 4), (LAPTOP, 2), (TOWER, 1)];
            let seq = seq.iter().find(|(id, _)| *id == returns_on).unwrap().1;
            let returned = [current(returns_on), has(returns_on, &[HOME, WORK])];
            phone.receive_all(returns_on, seq, 40, &returned);
            assert_eq!(phone.told_to_clear(), NOTHING);
            assert!(phone.lists_work());
            phone.starts_over(start);
            let deleted = said(returns_on, &[HOME], Some(50), &[]);
            phone.receive_all(returns_on, seq + 1, 50, &[deleted]);
            assert_eq!(phone.clears(), 1, "{start:?} {returns_on}");
            assert_eq!(phone.told_to_clear(), NOTHING);
        }
    }
}

#[test]
fn an_old_file_read_first_when_sync_starts_over_is_not_a_return() {
    let both = [HOME, WORK];
    let first = [
        space(HOME, true),
        space(WORK, false),
        current(DESK),
        has(DESK, &both),
    ];
    let deleted = [said(DESK, &[HOME], Some(20), &[])];
    let mut phone = Phone::new();
    phone.receive_all(DESK, 1, 10, &first);
    phone.receive_all(DESK, 2, 20, &deleted);
    assert_eq!(phone.clears(), 1);

    let receipts = phone.receipts;
    let mut phone = Phone::new();
    phone.receipts = receipts;
    phone.receive_all(DESK, 1, 10, &first);
    assert_eq!(phone.told_to_clear(), NOTHING);
    phone.receive_all(DESK, 2, 20, &deleted);
    phone.receive_all(
        LAPTOP,
        1,
        21,
        &[current(LAPTOP), said(LAPTOP, &[HOME], Some(21), &[])],
    );
    assert_eq!(phone.told_to_clear(), NOTHING);
    assert!(!phone.lists_work());
}

#[test]
fn a_deletion_accepted_when_an_older_file_arrives_late_updates_the_view_in_that_cycle() {
    let mut phone = Phone::new();
    let values = [
        space(HOME, true),
        space(WORK, false),
        current(DESK),
        has(DESK, &[HOME, WORK]),
    ];
    phone.receive_all(DESK, 1, 10, &values);
    phone.cycle();
    phone.receive_all(DESK, 3, 30, &[said(DESK, &[HOME], Some(30), &[])]);
    phone.cycle();
    assert!(phone.lists_work());
    phone.receive_all(DESK, 2, 20, &[has(DESK, &[HOME, WORK])]);
    let out = phone.cycle();
    assert_eq!(out.deleted_spaces.len(), 1);
    let shown = out.view.expect("the Space leaves the list").profiles;
    assert!(shown.iter().all(|profile| profile.sync_id != WORK));
}

#[test]
fn deleting_the_last_space_too_keeps_only_that_one() {
    for together in [false, true] {
        let mut phone = phone_told_of_the_deletion();
        if !together {
            assert_eq!(phone.clears(), 1);
        }
        let deleted = json!({ "h": [], "g": { HOME: 20, WORK: 10 }, "o": [] });
        phone.receive_all(DESK, 2, 20, &[(format!("spaces:{DESK}"), deleted)]);
        for _ in 0..2 {
            let expected = if together { &[WORK][..] } else { &[] };
            assert_eq!(phone.told_to_clear(), expected);
            let shown = phone.companion.view().unwrap().profiles;
            let shown: Vec<&str> = shown.iter().map(|p| p.sync_id.as_str()).collect();
            assert_eq!(shown, [HOME]);
            phone.restart();
        }
    }
}

#[test]
fn removing_a_space_from_sync_or_deleting_the_only_one_deletes_nothing() {
    let removed = [
        space(HOME, true),
        (format!("prof:{WORK}"), Value::Null),
        current(DESK),
        has(DESK, &[HOME]),
    ];
    let only_one = [
        space(WORK, true),
        (format!("prof:{HOME}"), Value::Null),
        current(DESK),
        said(DESK, &[], Some(10), &[]),
    ];
    for (values, listed) in [(removed, false), (only_one, true)] {
        let mut phone = Phone::new();
        phone.receive_all(DESK, 1, 10, &values);
        assert_eq!(phone.told_to_clear(), NOTHING);
        assert_eq!(phone.lists_work(), listed);
    }
}
