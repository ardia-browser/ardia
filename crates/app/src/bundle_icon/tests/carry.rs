use super::*;

fn wearing(icon: Option<&str>, ours: &[&str]) -> Arc<FakeDisk> {
    worn(fake(icon, true), ours)
}

fn worn(disk: Arc<FakeDisk>, ours: &[&str]) -> Arc<FakeDisk> {
    let written = ours.iter().fold(Vec::new(), |written, id| {
        remembered(&written, &format!("fp-{id}"), id)
    });
    disk.remember(written);
    disk
}

fn carry(disk: &Arc<FakeDisk>) -> Option<bool> {
    BundleIconWriter::new(disk.clone()).carry_to(Path::new("Update.app"))
}

#[test]
fn only_an_icon_ardia_put_there_goes_to_the_update() {
    let picked = wearing(Some("plum"), &["noir", "plum"]);
    assert_eq!(carry(&picked), Some(true));
    assert_eq!(*picked.update.lock().unwrap(), Some("plum".into()));

    let finders = wearing(Some("users"), &["plum"]);
    let plain = wearing(None, &["plum"]);
    let damaged = wearing(Some("plum"), &["plum"]);
    damaged.damaged.store(true, Ordering::SeqCst);
    for disk in [finders, plain, damaged] {
        let written = disk.written();
        assert_eq!(carry(&disk), None);
        assert_eq!(*disk.update.lock().unwrap(), None);
        assert_eq!(disk.written(), written);
    }
}

#[test]
fn an_update_that_waited_loses_a_pick_the_user_has_since_dropped() {
    for now in [None, Some("users")] {
        let disk = wearing(Some("plum"), &["plum"]);
        assert_eq!(carry(&disk), Some(true));
        *disk.icon.lock().unwrap() = now.map(str::to_owned);
        assert_eq!(carry(&disk), None);
        assert_eq!(*disk.update.lock().unwrap(), None, "{now:?}");
    }
}

#[test]
fn a_pick_made_just_before_the_quit_reaches_the_update() {
    for (shown, carried) in [("noir", Some("noir")), ("default", None)] {
        let disk = wearing(Some("plum"), &["plum"]);
        let writer = BundleIconWriter::new(disk.clone());
        assert_eq!(writer.carry_to(Path::new("Update.app")), Some(true));
        let still_queued = writer.ticket(Some(shown));
        let copied = writer.carry_latest_to(Path::new("Update.app"), shown);
        assert_eq!(copied, carried.map(|_| true), "{shown}");
        assert_eq!(disk.update.lock().unwrap().as_deref(), carried);
        assert_eq!(disk.icon.lock().unwrap().as_deref(), carried);
        assert_eq!(writer.sync_now(still_queued, shown), None);
        assert_eq!(writer.waiting_pick(), None);
    }
}

#[test]
fn a_pick_the_app_cant_take_never_sends_the_old_one_to_the_update() {
    for shown in ["noir", "default"] {
        let disk = worn(fake(Some("plum"), false), &["plum"]);
        let writer = BundleIconWriter::new(disk.clone());
        let update = Path::new("Update.app");
        assert_eq!(writer.carry_latest_to(update, "plum"), Some(true));
        assert_eq!(disk.update.lock().unwrap().as_deref(), Some("plum"));
        assert_eq!(writer.carry_latest_to(update, shown), None, "{shown}");
        assert_eq!(*disk.update.lock().unwrap(), None, "{shown}");
        assert_eq!(disk.icon.lock().unwrap().as_deref(), Some("plum"));
    }
}

#[test]
fn a_refused_copy_leaves_the_installed_app_wearing_the_pick() {
    let disk = wearing(Some("plum"), &["plum"]);
    disk.fails_writes.store(true, Ordering::SeqCst);
    assert_eq!(carry(&disk), Some(false));
    assert_eq!(*disk.icon.lock().unwrap(), Some("plum".into()));
    assert_eq!(*disk.update.lock().unwrap(), None);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ended {
    BeforeTheRecord,
    BeforeTheCopy,
    AfterTheCopy,
}

#[test]
fn every_way_a_quit_can_end_leaves_the_next_launch_the_right_icon() {
    let mut seen = 0;
    for ended in [
        Ended::BeforeTheRecord,
        Ended::BeforeTheCopy,
        Ended::AfterTheCopy,
    ] {
        for next in ["the old version", "the update", "a redrawn update"] {
            for shown in ["plum", "noir", "default"] {
                let case = format!("{ended:?}, {next} opens on {shown}");
                let disk = wearing(Some("plum"), &["noir", "plum"]);
                disk.fails_writes
                    .store(ended == Ended::BeforeTheCopy, Ordering::SeqCst);
                if ended != Ended::BeforeTheRecord {
                    carry(&disk);
                }
                disk.fails_writes.store(false, Ordering::SeqCst);
                let copied = disk.update.lock().unwrap().clone();
                assert_eq!(copied.is_some(), ended == Ended::AfterTheCopy, "{case}");
                if next != "the old version" {
                    *disk.icon.lock().unwrap() = copied;
                }
                if next == "a redrawn update" {
                    *disk.artwork.lock().unwrap() = "new";
                }

                let worn = disk.icon.lock().unwrap().is_some();
                let expected = match shown {
                    "default" if worn => Step::Clear,
                    "default" => Step::Keep,
                    "plum" if worn && next != "a redrawn update" => Step::Keep,
                    _ => Step::Write,
                };
                let launched = BundleIconWriter::new(disk.clone());
                assert_eq!(sync(&launched, shown, false), Some(expected), "{case}");
                let wanted = (shown != "default").then(|| shown.to_owned());
                assert_eq!(*disk.icon.lock().unwrap(), wanted, "{case}");
                assert_eq!(sync(&launched, shown, false), Some(Step::Keep), "{case}");
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 27);
}

#[test]
fn a_redraw_that_failed_is_still_owed_after_the_next_update() {
    let disk = wearing(Some("plum"), &["plum"]);
    assert_eq!(carry(&disk), Some(true));
    *disk.artwork.lock().unwrap() = "new";
    disk.fails_writes.store(true, Ordering::SeqCst);
    let launched = BundleIconWriter::new(disk.clone());
    assert_eq!(sync(&launched, "plum", false), Some(Step::Write));
    disk.fails_writes.store(false, Ordering::SeqCst);
    assert_eq!(launched.carry_to(Path::new("Update.app")), Some(true));
    assert_eq!(launched.state_now("plum"), "missing");
    let updated = BundleIconWriter::new(disk);
    assert_eq!(sync(&updated, "plum", false), Some(Step::Write));
    assert_eq!(updated.state_now("plum"), "picked");
}
