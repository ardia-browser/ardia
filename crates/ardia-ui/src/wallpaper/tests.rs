use super::*;
use crate::tests::support::Browser;
use chrono::NaiveDate;

#[test]
fn daily_uses_the_local_calendar_day_even_across_month_and_year_boundaries() {
    for (year, month, day) in [(1969, 12, 31), (2024, 2, 29), (2026, 3, 8), (2026, 12, 31)] {
        let day = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        assert_ne!(morning_on(day), morning_on(day.succ_opt().unwrap()));
        assert_eq!(
            morning_on(day.pred_opt().unwrap()),
            morning_on(day.succ_opt().unwrap())
        );
    }
    assert!(!morning_on(NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()));
}

#[test]
fn each_picture_keeps_its_own_bounded_crop() {
    let mut prefs = Preferences::default();
    for (i, mode) in [Mode::Dawn, Mode::Daily, Mode::Custom, Mode::Morning]
        .into_iter()
        .enumerate()
    {
        prefs.mode = mode;
        prefs.set_frame(Frame {
            x: i as f32 / 4.,
            y: -1.,
            zoom: 7.,
        });
    }
    prefs.normalize(true);
    for (i, mode) in [Mode::Dawn, Mode::Daily, Mode::Custom, Mode::Morning]
        .into_iter()
        .enumerate()
    {
        prefs.mode = mode;
        assert_eq!(
            prefs.frame(),
            Frame {
                x: i as f32 / 4.,
                y: 0.,
                zoom: 3.
            }
        );
    }
    prefs.mode = Mode::Custom;
    prefs.normalize(false);
    assert_eq!(prefs.mode, Mode::Default);
    prefs.mode = Mode::Custom;
    assert_eq!(prefs.frame(), Frame::default());
}

#[test]
fn local_photo_survives_switching_scenes_and_restarting_but_not_deletion() {
    let temp = tempfile::tempdir().unwrap();
    let pictures = tempfile::tempdir().unwrap();
    let open = || Arc::new(Wallpapers::new(Some(temp.path())));
    let store = open();
    let profile = ProfileId::new("../Work");
    let mut entry = Entry::default();
    let picture = Picture::jpeg(photo::import(&sample_photo(pictures.path())).unwrap()).unwrap();
    let id = picture.image.id;
    entry.selection.photo = Some(picture);
    let prefs = &mut entry.selection.prefs;
    prefs.mode = Mode::Custom;
    prefs.set_frame(Frame {
        x: 0.4,
        y: 0.6,
        zoom: 1.5,
    });
    prefs.mode = Mode::Dawn;
    prefs.tint = Some(0x234567);
    let revision = entry.revision.clone();
    store.entries.lock().insert(profile.clone(), entry);
    store.save(&profile, &revision).unwrap();
    let mut restored = open().load(&profile).unwrap();
    assert_eq!(restored.prefs.mode, Mode::Dawn);
    assert_eq!(restored.prefs.tint, Some(0x234567));
    restored.prefs.mode = Mode::Custom;
    assert_eq!(restored.prefs.frame().zoom, 1.5);
    assert_eq!(restored.photo.unwrap().image.id, id);
    assert!(
        open()
            .load(&ProfileId::new("../work"))
            .unwrap()
            .photo
            .is_none()
    );
    let forget = store.forget(&profile);
    forget();
    store.save(&profile, &revision).unwrap();
    assert!(open().load(&profile).unwrap().photo.is_none());
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[gpui::test]
fn cancelled_or_late_photo_selection_respects_a_newer_choice(cx: &mut gpui::TestAppContext) {
    let pictures = tempfile::tempdir().unwrap();
    let fixture = sample_photo(pictures.path());
    let browser = Browser::open(cx);
    let profile = browser.profile();
    let host: Arc<dyn UiHost> = browser.host.clone();
    let pick = |cx: &mut gpui::TestAppContext| {
        browser.update(cx, |_, window, cx| choose(&host, &profile, window, cx))
    };
    let state = |cx: &mut gpui::TestAppContext| cx.update(|cx| panel(&host, &profile, cx));
    assert_eq!(state(cx).prefs.mode, Mode::Default);
    pick(cx);
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(state(cx).prefs.mode, Mode::Default);
    pick(cx);
    cx.update(|cx| change(&host, &profile, |p| p.mode = Mode::Solid, cx));
    cx.simulate_path_prompt_response(|_| Some(vec![fixture.clone()]));
    cx.run_until_parked();
    assert_eq!(state(cx).prefs.mode, Mode::Solid);
    assert!(state(cx).photo.is_none());
    pick(cx);
    cx.simulate_path_prompt_response(|_| Some(vec![fixture.clone()]));
    cx.run_until_parked();
    assert_eq!(state(cx).prefs.mode, Mode::Custom);
    let private = ProfileId::incognito(&ardia_state::WindowId::new("private"), &profile);
    cx.update(|cx| {
        assert!(current(&host, &private, cx).is_none());
        assert!(!host.wallpapers().entries.lock().contains_key(&private));
        remove_photo(&host, &profile, cx);
    });
    assert!(state(cx).photo.is_none());
    assert_eq!(state(cx).prefs.mode, Mode::Default);
}

#[gpui::test]
fn a_queued_wallpaper_edit_holds_the_quit_drain_until_it_is_written(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let browser = Browser::open_with(cx, |host| host.persist_wallpapers(temp.path()));
    let profile = browser.profile();
    let host: Arc<dyn UiHost> = browser.host.clone();
    cx.run_until_parked();
    let store = host.wallpapers().clone();
    let now = std::time::Instant::now;
    assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::DONE);
    cx.update(|cx| change(&host, &profile, |p| p.mode = Mode::Solid, cx));
    assert!(
        !store.saved_by(now()).finished,
        "a quit right after the edit waits for its write"
    );
    cx.run_until_parked();
    assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::DONE);
    let restored = Wallpapers::new(Some(temp.path())).load(&profile).unwrap();
    assert_eq!(restored.prefs.mode, Mode::Solid);
}

#[test]
fn the_quit_drain_reports_writes_in_flight_and_writes_that_never_ran() {
    let store = Arc::new(Wallpapers::default());
    let now = std::time::Instant::now;
    let write = store.begin_write();
    assert_eq!(
        store.saved_by(now()),
        ardia_state::settled::Settled::RUNNING
    );
    let (waiting, waited) = std::sync::mpsc::channel();
    let drain = {
        let store = store.clone();
        std::thread::spawn(move || {
            waiting.send(()).unwrap();
            store.saved_by(now() + std::time::Duration::from_secs(30))
        })
    };
    waited.recv().unwrap();
    write.done(true);
    assert_eq!(drain.join().unwrap(), ardia_state::settled::Settled::DONE);
    drop(store.begin_write());
    assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::FAILED);
}
