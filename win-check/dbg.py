f="crates/ardia-sync/src/idle_pages_tests.rs"; s=open(f).read()
s+='''
fn dump(when: &str, m: &Mac) {
    let s = m.store.snapshot();
    let front = s.main_window_for(Some(&profile())).cloned();
    for w in s.windows.values() {
        for id in &w.tab_ids {
            let t = &s.tabs[id];
            eprintln!("DBG {when} front={} win={} tab={} key={} kind={:?} url={} title={}", front.as_ref() == Some(&w.id), w.id, id, t.pin_key(), t.page.kind, t.url, t.title);
        }
    }
}

#[test]
fn dbg_two_windows() {
    let (_folder, macs) = three_macs(Shared::GroupMember);
    dump("start", &macs[0]);
    for m in &macs {
        open_win(&m.store, &profile(), None);
    }
    dump("window", &macs[0]);
    for (i, m) in macs.iter().enumerate() {
        show(m, &format!("{PAGE}{i}"), &format!("({i}) Chat"));
    }
    dump("shown", &macs[0]);
    for r in 0..4 {
        for (i, m) in macs.iter().enumerate() {
            m.cycles(1);
            dump(&format!("round{r} after{i}"), &macs[0]);
        }
    }
}
'''
open(f,"w").write(s)
