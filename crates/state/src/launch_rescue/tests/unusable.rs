use super::*;
use crate::persistence::session::usable_session;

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
        for copies in [
            Copies::Missing,
            Copies::Whole,
            Copies::WholeBehindAnEmptyOne,
        ] {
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
                    assert_eq!(rescued, tries && usable, "{case}");
                    let written = saved_session(&dir);
                    assert_eq!(written.is_some(), rescued, "{case}");
                    if let Some(written) = written {
                        let problem = usable_session(&written).err();
                        let newer = aside == Aside::FromANewerBuild;
                        assert_eq!(problem, newer.then_some("newer"), "{case}");
                        dir.remove(SESSION).unwrap();
                        dir.remove(TRIED).unwrap();
                        remember(&dir, memory);
                    }
                    assert_eq!(dir.exists(TRIED), memory != Memory::Nothing, "{case}");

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
