use ardia_state::persistence::DataDir;
use ardia_state::persistence::session::LoadOptions;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, BrowserStore, NewTab};
use std::time::{Duration, Instant};

#[test]
fn busy() {
    let number = |name: &str| std::env::var(name).unwrap().parse::<u64>().unwrap();
    let (tabs, tries) = (number("TABS"), number("TRIES"));
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    let window = store
        .dispatch(Action::OpenWindow { kind: WindowKind::Main, profile: None, url: None, frame: None })
        .unwrap()
        .window
        .unwrap();
    let open = |n: u64| {
        store
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab { url: Some(format!("https://example.com/{n}")), ..NewTab::default() },
            })
            .unwrap();
    };
    (0..tabs).for_each(open);
    store.flush(Duration::from_secs(60));
    let mut took = Vec::new();
    let mut lost = 0;
    for turn in 0..tries {
        std::thread::sleep(Duration::from_millis(100 + turn * 37 % 400));
        open(tabs + turn);
        std::thread::sleep(Duration::from_millis(turn * 53 % 200));
        let asked = Instant::now();
        let saved = store.flush_before_quit(Duration::from_secs(2));
        took.push(asked.elapsed().as_millis());
        if !saved {
            lost += 1;
            store.flush(Duration::from_secs(60));
        }
    }
    took.sort();
    println!("BUSY side {} load {} tabs {tabs} tries {tries} lost {lost} median {} p90 {} max {}", std::env::var("SIDE").unwrap(), std::env::var("LOAD").unwrap(), took[took.len() / 2], took[took.len() * 9 / 10], took[took.len() - 1]);
}
