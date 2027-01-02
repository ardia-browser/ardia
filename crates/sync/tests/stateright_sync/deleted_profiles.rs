use std::hash::{Hash, Hasher};
use std::sync::Arc;

use state::actions::Action as Edit;
use state::ids::IdGen;
use state::persistence::session::{LoadOptions, SessionData};
use state::sync::SyncDoc;
use state::{BrowserState, BrowserStore, ProfileId};
use stateright::{Checker, Model, Property};
use sync::host::SyncHost;
use sync::profile_sync::{RETIRE, finish_retirement, mark_profile_synced};
use sync::session_marks::settle_retired;
use sync::store::Scopes;

use super::{bounded, now};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Session {
    HasWork,
    Deleted,
    DeletionSettled,
}

const SESSIONS: [Session; 3] = [Session::HasWork, Session::Deleted, Session::DeletionSettled];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Wanted {
    Synced,
    Off,
    DeletedHere,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Delete,
    Choose(bool),
    Quit(Session),
    Crash(Session),
    Settle,
    Link,
    Retire,
}

#[derive(Clone, Debug, PartialEq)]
struct Computer {
    doc: SyncDoc,
    session: Session,
    wanted: Wanted,
    just_linked: bool,
    turned_back_on: bool,
}

impl Hash for Computer {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.doc.to_value().to_string().hash(state);
        (self.session, self.wanted).hash(state);
        (self.just_linked, self.turned_back_on).hash(state);
    }
}

struct Restores {
    work: ProfileId,
    twin: ProfileId,
    hosts: [SyncHost; 3],
}

impl Restores {
    fn new() -> Self {
        let fresh = BrowserState::from_session(SessionData::fresh(LoadOptions::default()), now());
        let store = BrowserStore::in_memory(fresh, IdGen::with_launch("restores"));
        let create = || {
            let made = store.dispatch(Edit::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            });
            made.unwrap().profile.unwrap()
        };
        let (work, twin) = (create(), create());
        let saved = || {
            let state = (*store.snapshot()).clone();
            let store = BrowserStore::in_memory(state, IdGen::with_launch("start"));
            SyncHost::detached(Arc::new(store))
        };
        let has_work = saved();
        let _ = store.dispatch(Edit::DeleteProfile {
            profile: work.clone(),
        });
        let deleted = saved();
        let _ = store.dispatch(Edit::ForgetSyncRetired {
            profiles: vec![work.to_string()],
        });
        let hosts = [has_work, deleted, saved()];
        Restores { work, twin, hosts }
    }

    fn state(&self, session: Session) -> Arc<BrowserState> {
        self.hosts[session as usize].state()
    }

    fn settle(&self, computer: &mut Computer) {
        settle_retired(&mut computer.doc, &self.state(computer.session));
        if computer.session == Session::Deleted {
            computer.wanted = Wanted::DeletedHere;
        }
    }

    fn syncs(&self, doc: &SyncDoc, profile: &ProfileId) -> bool {
        doc.profiles
            .get(profile.as_str())
            .is_some_and(|link| link.enabled && !link.extra.contains_key(RETIRE))
    }
}

impl Model for Restores {
    type State = Computer;
    type Action = Action;

    fn init_states(&self) -> Vec<Computer> {
        vec![Computer {
            doc: SyncDoc {
                enabled: true,
                ..SyncDoc::default()
            },
            session: Session::HasWork,
            wanted: Wanted::Synced,
            just_linked: false,
            turned_back_on: false,
        }]
    }

    fn actions(&self, computer: &Computer, actions: &mut Vec<Action>) {
        if computer.session == Session::HasWork {
            actions.push(Action::Delete);
        }
        actions.extend([false, true].map(Action::Choose));
        actions.extend(SESSIONS.map(Action::Quit));
        actions.extend(SESSIONS.map(Action::Crash));
        actions.extend([Action::Settle, Action::Link, Action::Retire]);
    }

    fn next_state(&self, computer: &Computer, action: Action) -> Option<Computer> {
        let mut next = computer.clone();
        next.just_linked = action == Action::Link;
        match action {
            Action::Delete => next.session = Session::Deleted,
            Action::Choose(on) => {
                if mark_profile_synced(&mut next.doc, &self.work, on) {
                    next.turned_back_on |= on && next.wanted == Wanted::DeletedHere;
                    next.wanted = if on { Wanted::Synced } else { Wanted::Off };
                }
            }
            Action::Quit(session) => {
                self.settle(&mut next);
                next.session = session;
            }
            Action::Crash(session) => next.session = session,
            Action::Settle => self.settle(&mut next),
            Action::Link => {
                let host = &self.hosts[next.session as usize];
                sync::links::link_profiles(&mut next.doc, &mut Scopes::new(), host);
                for (profile, link) in &mut next.doc.profiles {
                    link.sync_id = format!("sync-{profile}");
                }
            }
            Action::Retire => {
                let retiring = next.doc.profiles.get(self.work.as_str());
                if !retiring.is_some_and(|link| link.extra.contains_key(RETIRE)) {
                    return None;
                }
                let state = self.state(next.session);
                finish_retirement(&mut next.doc, &state, self.work.as_str());
            }
        }
        Some(next)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("a deleted profile never syncs unasked", |m, c| {
                c.wanted == Wanted::Synced || !m.syncs(&c.doc, &m.work)
            }),
            Property::<Self>::always("a wanted profile syncs once linked", |m, c| {
                !(c.just_linked && c.session == Session::HasWork && c.wanted == Wanted::Synced)
                    || m.syncs(&c.doc, &m.work)
            }),
            Property::<Self>::always("a namesake always syncs", |m, c| {
                !c.just_linked || m.syncs(&c.doc, &m.twin)
            }),
            Property::<Self>::sometimes("a restored profile stays local", |m, c| {
                c.just_linked
                    && c.session == Session::HasWork
                    && c.wanted == Wanted::DeletedHere
                    && !c.doc.profiles.contains_key(m.work.as_str())
            }),
            Property::<Self>::sometimes("a restored profile syncs again when asked", |m, c| {
                c.just_linked && c.turned_back_on && m.syncs(&c.doc, &m.work)
            }),
        ]
    }
}

#[test]
fn stateright_deleted_profiles() {
    let checker = bounded::explore(Restores::new().checker().threads(2), 20_000);
    eprintln!("{} distinct states", checker.unique_state_count());
}
