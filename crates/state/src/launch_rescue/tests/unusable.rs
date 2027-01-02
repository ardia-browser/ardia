use super::*;
use crate::persistence::session::usable_session;
use crate::persistence::test_support::refusing_to_settle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aside {
    Whole,
    FromANewerBuild,
    NoBytes,
    Cut,
    NotText,
    TooLarge,
    NoSession,
    NotAFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copies {
    Missing,
    Whole,
    WholeBehindAnEmptyOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Memory {
    Nothing,
    SameTry,
    Damaged,
}

const ASIDES: [Aside; 8] = [
    Aside::Whole,
    Aside::FromANewerBuild,
    Aside::NoBytes,
    Aside::Cut,
    Aside::NotText,
    Aside::TooLarge,
    Aside::NoSession,
    Aside::NotAFile,
];
const COPIES: [Copies; 3] = [
    Copies::Missing,
    Copies::Whole,
    Copies::WholeBehindAnEmptyOne,
];
const FROM_A_NEWER_BUILD: &str = r#"{"version":9999,"tabs":[]}"#;

fn put(dir: &DataDir, aside: Aside) {
    let not_text = [&SAVED.as_bytes()[..SAVED.len() - 2], &[0xff], b"}"].concat();
    let bytes = match aside {
        Aside::Whole | Aside::TooLarge => SAVED.as_bytes(),
        Aside::FromANewerBuild => FROM_A_NEWER_BUILD.as_bytes(),
        Aside::NoBytes | Aside::NotAFile => b"",
        Aside::Cut => &SAVED.as_bytes()[..SAVED.len() / 2],
        Aside::NotText => &not_text,
        Aside::NoSession => b"{}",
    };
    let path = put_aside(dir, STAMP, bytes);
    match aside {
        Aside::TooLarge => {
            let file = File::options().write(true).open(&path).unwrap();
            file.set_len(Limits::SESSION.max_bytes as u64 + 9).unwrap();
        }
        Aside::NotAFile => {
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
        }
        _ => {}
    }
}

fn put_copies(dir: &DataDir, copies: Copies) {
    let put = |number: usize, hours: i64, session: &Value| {
        let at = now_ms() - hours * 3_600_000;
        let copy = json!({ "backupAt": at, "session": session }).to_string();
        dir.write_atomic(&format!("{DAILY_BACKUP}{number}.json"), copy.as_bytes())
            .unwrap();
    };
    if copies != Copies::Missing {
        put(1, 50, &serde_json::from_str(SAVED).unwrap());
    }
    if copies == Copies::WholeBehindAnEmptyOne {
        put(2, 25, &json!({ "version": 12, "tabs": [] }));
    }
}

fn remember(dir: &DataDir, memory: Memory) {
    let memory = match memory {
        Memory::Nothing => return,
        Memory::SameTry => json!({ "setAside": STAMP, "known": [STAMP] }).to_string(),
        Memory::Damaged => "{".to_owned(),
    };
    dir.write_atomic(TRIED, memory.as_bytes()).unwrap();
}

#[test]
fn an_unusable_set_aside_session_is_never_written_back_and_opens_a_good_copy() {
    let expected = addresses(&{
        let (_folder, dir) = data_dir();
        dir.write_atomic(SESSION, SAVED.as_bytes()).unwrap();
        load_state(&dir, LoadOptions::default(), now_ms()).0
    });
    assert!(!expected.is_empty());
    let mut fell_back = 0;
    for aside in ASIDES {
        for copies in COPIES {
            for memory in [Memory::Nothing, Memory::SameTry, Memory::Damaged] {
                for note in [JUST_SET_ASIDE, UNFINISHED] {
                    let case = format!("{aside:?} {copies:?} {memory:?} {note:?}");
                    let (_folder, dir) = data_dir();
                    put(&dir, aside);
                    put_copies(&dir, copies);
                    remember(&dir, memory);
                    let tries = match memory {
                        Memory::Nothing => true,
                        Memory::SameTry => !note.set_aside,
                        Memory::Damaged => false,
                    };
                    let usable = matches!(aside, Aside::Whole | Aside::FromANewerBuild);

                    let rescued = prepare(&dir, note).unwrap();
                    assert_eq!(rescued, tries, "{case}");
                    let written = saved_session(&dir);
                    assert_eq!(written.is_some(), tries && usable, "{case}");
                    if let Some(written) = written {
                        let problem = usable_session(&written).err();
                        let newer = aside == Aside::FromANewerBuild;
                        assert_eq!(problem, newer.then_some("newer"), "{case}");
                        dir.remove(SESSION).unwrap();
                    }
                    let remembered = tries || memory != Memory::Nothing;
                    assert_eq!(dir.exists(TRIED), remembered, "{case}");
                    forget_the_try(&dir).unwrap();
                    remember(&dir, memory);

                    let opened = opened(&dir, note);
                    let shown = addresses(&opened.store.snapshot());
                    let from_a_copy = !usable && copies != Copies::Missing;
                    let whole = aside == Aside::Whole || from_a_copy;
                    if tries && aside != Aside::FromANewerBuild {
                        let pages: &[String] = if whole { &expected } else { &[] };
                        assert_eq!(shown, pages, "{case}");
                    }
                    if tries && from_a_copy {
                        fell_back += 1;
                        let source = &opened.report.source;
                        let first = format!("{DAILY_BACKUP}1.json");
                        assert!(
                            matches!(source, SessionSource::Backup { name, .. } if *name == first),
                            "{case}: {source:?}"
                        );
                        assert!(opened.report.problem.is_none(), "{case}");
                    }
                    if !tries {
                        assert_eq!(opened.report.source, SessionSource::Fresh, "{case}");
                    }
                    assert_eq!(opened.tabs_unloaded, tries, "{case}");
                    if tries && aside == Aside::FromANewerBuild {
                        assert!(opened.report.newer_build, "{case}");
                        let kept = saved_session(&dir).unwrap();
                        assert_eq!(kept, FROM_A_NEWER_BUILD.as_bytes(), "{case}");
                    }
                }
            }
        }
    }
    assert_eq!(fell_back, 6 * 2 * 3);
}

#[test]
fn a_copy_opened_for_an_unusable_session_counts_as_the_try() {
    for aside in ASIDES {
        if matches!(aside, Aside::Whole | Aside::FromANewerBuild) {
            continue;
        }
        for copies in COPIES {
            for note in [JUST_SET_ASIDE, UNFINISHED] {
                let case = format!("{aside:?} {copies:?} {note:?}");
                let (_folder, dir) = data_dir();
                put(&dir, aside);
                put_copies(&dir, copies);
                let first = opened(&dir, note);
                let from_a_copy = matches!(first.report.source, SessionSource::Backup { .. });
                assert_eq!(from_a_copy, copies != Copies::Missing, "{case}");
                assert_eq!(dir.exists(SESSION), from_a_copy, "{case}");
                missing::crash(&first);

                let dir = DataDir::new(dir.root());
                if from_a_copy {
                    let again = opened(&dir, UNFINISHED);
                    assert_eq!(again.report.source, SessionSource::Primary, "{case}");
                    assert!(again.tabs_unloaded, "{case}");
                    missing::crash(&again);
                    fs::remove_file(dir.root().join(SESSION)).unwrap();
                }
                put_aside(&dir, "20261222-081600", SAVED.as_bytes());
                let dir = DataDir::new(dir.root());
                let last = opened(&dir, JUST_SET_ASIDE);
                assert_eq!(last.report.source, SessionSource::Fresh, "{case}");
                assert!(addresses(&last.store.snapshot()).is_empty(), "{case}");
                assert!(!last.tabs_unloaded, "{case}");
            }
        }
    }
}

#[test]
fn an_unusable_session_waits_for_a_start_that_can_remember_the_try() {
    let (_folder, dir) = data_dir();
    put(&dir, Aside::Cut);
    put_copies(&dir, Copies::Whole);
    let refused = refusing_to_settle(TRIED, || {
        open(dir.clone(), LoadOptions::default(), Some(JUST_SET_ASIDE)).unwrap()
    });
    assert!(matches!(refused.problem, Some(PersistError::Io(_))));
    assert_eq!(refused.report.source, SessionSource::Fresh);
    missing::crash(&refused);
    assert!(!dir.exists(TRIED) && !dir.exists(SESSION));

    let next = opened(&DataDir::new(dir.root()), UNFINISHED);
    assert!(matches!(next.report.source, SessionSource::Backup { .. }));
    assert!(next.tabs_unloaded && dir.exists(TRIED));
}
