use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[test]
fn a_mac_report_read_again_after_a_full_queue_keeps_its_id() {
    let dir = tempfile::tempdir().expect("dir");
    let owner = Owner {
        executable: "/Applications/Ardia.app/Contents/MacOS/Ardia".into(),
        bundle: "/Applications/Ardia.app".into(),
        ..Owner::default()
    };
    let body = json!({"procPath": owner.executable, "exception": {"signal": "SIGSEGV"},
        "pid": 700, "procLaunch": "2026-12-22 00:47:48.8769 +0000"});
    for name in ["Ardia-a.ips", "Ardia-b.ips"] {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("{{}}\n{body}")).expect("report");
        std::fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(UNIX_EPOCH + Duration::from_secs(9)))
            .expect("time");
    }
    crate::client::tests::with_a_stopped_worker(|client, fill_all_but, sent| {
        crate::native_crash::note_run(
            client.data_dir(),
            700,
            1_797_900_468_876,
            &Default::default(),
        );
        let consent = crate::consent_now();
        let report = || {
            report_new(client, &owner, dir.path(), consent.as_ref(), &|_| {
                Map::new()
            })
        };
        fill_all_but(2);
        assert_eq!(report(), 1);
        let mut ids = sent();
        assert_eq!(report(), 2);
        ids.extend(sent());
        assert_eq!(ids.len(), 3);
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 2, "one ID for each report");
        assert_eq!(report(), 0);
    });
}

#[test]
fn a_failed_start_a_full_queue_refused_is_sent_by_the_next_look_and_only_once() {
    crate::client::tests::with_a_stopped_worker(|client, fill_all_but, sent| {
        let consent = crate::consent_now();
        let look = |written: i64| {
            start_failure_is_due(client, written, consent.as_ref())
                && report_start_failure(client, written, &Map::new(), consent.as_ref())
        };
        fill_all_but(0);
        assert!(!look(9_000));
        assert!(start_failure_is_due(client, 9_000, consent.as_ref()));
        sent();
        assert!(look(9_000));
        let disk = std::fs::read_to_string(client.data_dir().join("telemetry.json"));
        assert!(
            !disk.expect("saved").contains(START_FAILURE_FIELD),
            "the mark reached the disk before the queued report did"
        );
        let first = sent();
        assert!(!look(9_000));
        client.save_fields(Map::from_iter([(START_FAILURE_FIELD.into(), Value::Null)]));
        assert!(look(9_000), "the mark was lost in a crash");
        assert_eq!(sent(), first, "one ID for one failed start");
        assert!(look(9_001), "another failed start");
    });
}
