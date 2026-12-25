use std::sync::Weak;

use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::GlobalShortcuts;
use ashpd::zbus;
use ashpd::zvariant::{OwnedObjectPath, OwnedValue};
use futures::channel::mpsc::UnboundedReceiver;
use futures::future::Either;
use futures::{FutureExt, StreamExt};

use super::hop;
use super::portal::{Asked, admit, bind, close, key_signal, session_path, shortcut_id, trigger};
use crate::coordinator::AppCoordinator;
use crate::global_hotkey::Chord;
use crate::global_hotkey::registry::Presses;
use crate::global_hotkey::search::HotKeyRole;

const KDE_SHORTCUTS: &str = "org.kde.kglobalaccel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub ticket: u64,
    pub chord: Chord,
}

pub type Wants = [Option<Want>; 2];

trait Desktop {
    type Bound;

    async fn forget(&mut self, shortcut: &str);

    async fn close(&mut self, bound: Self::Bound);

    async fn bind(&mut self, asked: &[Asked]) -> Option<(Self::Bound, Vec<String>)>;
}

struct Together<D: Desktop> {
    desktop: D,
    bound: Option<D::Bound>,
    registered: [bool; 2],
    known: [Option<Chord>; 2],
}

impl<D: Desktop> Together<D> {
    fn new(desktop: D) -> Self {
        Together {
            desktop,
            bound: None,
            registered: [false; 2],
            known: [None; 2],
        }
    }

    async fn apply(&mut self, wants: &Wants) -> [bool; 2] {
        if let Some(bound) = self.bound.take() {
            self.desktop.close(bound).await;
        }
        let registered = std::mem::take(&mut self.registered);
        let mut asked = Vec::new();
        for role in HotKeyRole::ALL {
            let known = &mut self.known[role.index()];
            let wanted = wants[role.index()].map(|want| want.chord);
            let outdated = match (*known, wanted) {
                (Some(old), Some(new)) => old != new,
                (Some(_), None) => registered[role.index()],
                (None, _) => false,
            };
            if outdated {
                self.desktop.forget(shortcut_id(role)).await;
                *known = None;
            }
            if let Some(chord) = wanted {
                *known = Some(chord);
                asked.push(Asked {
                    role,
                    id: shortcut_id(role).to_owned(),
                    trigger: trigger(chord),
                });
            }
        }
        if !asked.is_empty()
            && let Some((bound, listed)) = self.desktop.bind(&asked).await
        {
            self.bound = Some(bound);
            for asked in &asked {
                self.registered[asked.role.index()] = listed.contains(&asked.id);
            }
        }
        self.registered
    }
}

struct PortalDesktop<'a> {
    portal: &'a GlobalShortcuts,
    kde: bool,
}

impl Desktop for PortalDesktop<'_> {
    type Bound = Session<GlobalShortcuts>;

    async fn forget(&mut self, shortcut: &str) {
        if !self.kde {
            return;
        }
        if let Err(problem) = kde_forget(self.portal.connection(), shortcut).await {
            log::info!("KDE kept the old key of {shortcut}: {problem}");
        }
    }

    async fn close(&mut self, bound: Self::Bound) {
        close(&bound).await;
    }

    async fn bind(&mut self, asked: &[Asked]) -> Option<(Self::Bound, Vec<String>)> {
        match bind(self.portal, asked, None).await {
            Ok(bound) => bound,
            Err(problem) => {
                log::info!("the global shortcuts portal refused the shortcuts: {problem}");
                None
            }
        }
    }
}

async fn kde_forget(connection: &zbus::Connection, shortcut: &str) -> zbus::Result<()> {
    let service = |path: String, interface: &'static str, method: &'static str| async move {
        connection
            .call_method(Some(KDE_SHORTCUTS), path, Some(interface), method, &())
            .await
    };
    let components: Vec<OwnedObjectPath> = service(
        "/kglobalaccel".to_owned(),
        "org.kde.KGlobalAccel",
        "allComponents",
    )
    .await?
    .body()
    .deserialize()?;
    for component in components {
        let names: Vec<String> = service(
            component.to_string(),
            "org.kde.kglobalaccel.Component",
            "shortcutNames",
        )
        .await?
        .body()
        .deserialize()?;
        if !names.iter().any(|name| name == shortcut) {
            continue;
        }
        let name: OwnedValue = connection
            .call_method(
                Some(KDE_SHORTCUTS),
                component.as_str(),
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.kde.kglobalaccel.Component", "uniqueName"),
            )
            .await?
            .body()
            .deserialize()?;
        let name: &str = (&name).try_into()?;
        connection
            .call_method(
                Some(KDE_SHORTCUTS),
                "/kglobalaccel",
                Some("org.kde.KGlobalAccel"),
                "unregister",
                &(name, shortcut),
            )
            .await?;
    }
    Ok(())
}

fn revoke(coordinator: &Weak<AppCoordinator>, wants: &Wants, bound: [bool; 2]) {
    for role in HotKeyRole::ALL {
        if let Some(want) = wants[role.index()].filter(|_| !bound[role.index()]) {
            hop(coordinator, move |app| {
                super::revoked(app, role, want.ticket);
            });
        }
    }
}

pub async fn serve(
    coordinator: Weak<AppCoordinator>,
    kde: bool,
    mut waiting: UnboundedReceiver<Wants>,
) {
    let Some(first) = waiting.next().await else {
        return;
    };
    let connected = async {
        let portal = GlobalShortcuts::new().await?;
        let keys = portal.receive_all_signals().await?;
        Ok::<_, ashpd::Error>((portal, keys))
    };
    let (portal, mut keys) = match connected.await {
        Ok(connected) => connected,
        Err(problem) => {
            log::info!("the desktop has no global shortcuts portal: {problem}");
            revoke(&coordinator, &first, [false; 2]);
            while let Some(wants) = waiting.next().await {
                revoke(&coordinator, &wants, [false; 2]);
            }
            return;
        }
    };
    let portal = PortalDesktop {
        portal: &portal,
        kde,
    };
    let mut shortcuts = Together::new(portal);
    let mut presses = Presses::default();
    let mut live: Wants = [None; 2];
    let mut next = Some(first);
    loop {
        if let Some(mut wants) = next.take() {
            while let Some(Some(newer)) = waiting.next().now_or_never() {
                wants = newer;
            }
            let bound = shortcuts.apply(&wants).await;
            for role in HotKeyRole::ALL {
                presses.forget(role);
                live[role.index()] = wants[role.index()].filter(|_| bound[role.index()]);
            }
            revoke(&coordinator, &wants, bound);
        }
        match futures::future::select(waiting.next(), keys.next()).await {
            Either::Left((Some(wants), _)) => next = Some(wants),
            Either::Right((Some(message), _)) => {
                let Some(signal) = key_signal(&message) else {
                    continue;
                };
                let session = shortcuts.bound.as_ref().and_then(session_path);
                if session.as_deref() != Some(signal.session.as_str()) {
                    continue;
                }
                let pressed = HotKeyRole::ALL
                    .into_iter()
                    .find(|role| shortcut_id(*role) == signal.id)
                    .and_then(|role| Some((role, live[role.index()]?.ticket)));
                let Some((role, ticket)) = pressed else {
                    continue;
                };
                if admit(&mut presses, role, &signal) {
                    let token = signal.token;
                    hop(&coordinator, move |app| {
                        super::pressed(app, role, ticket, token);
                    });
                }
            }
            Either::Left((None, _)) | Either::Right((None, _)) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::portal::{Asked, shortcut_id, trigger};
    use super::{Desktop, Together, Want, Wants};
    use crate::global_hotkey::search::HotKeyRole::{self, Search};
    use crate::global_hotkey::{Chord, MOD_OPTION};

    const KEYS: [char; 3] = ['j', 'k', 'u'];

    fn chord(key: char) -> Chord {
        Chord {
            key_code: u32::from(key),
            modifiers: MOD_OPTION,
        }
    }

    fn wants(little: Option<char>, search: Option<char>) -> Wants {
        [little, search].map(|key| {
            key.map(|key| Want {
                ticket: 1,
                chord: chord(key),
            })
        })
    }

    #[derive(Default)]
    struct Kde {
        kept: BTreeMap<String, Option<String>>,
        says_no: bool,
    }

    impl Kde {
        fn set_by_hand(&mut self, role: HotKeyRole, key: char) {
            self.kept
                .insert(shortcut_id(role).to_owned(), trigger(chord(key)));
        }

        fn keys(&self) -> [Option<String>; 2] {
            HotKeyRole::ALL.map(|role| self.kept.get(shortcut_id(role)).cloned().flatten())
        }
    }

    impl Desktop for Kde {
        type Bound = ();

        async fn forget(&mut self, shortcut: &str) {
            self.kept.remove(shortcut);
        }

        async fn close(&mut self, _: ()) {}

        async fn bind(&mut self, asked: &[Asked]) -> Option<((), Vec<String>)> {
            assert!(
                !asked.is_empty(),
                "KDE's portal breaks down on an empty list"
            );
            for asked in asked {
                if !self.kept.contains_key(&asked.id) {
                    let taken = self.kept.values().any(|key| *key == asked.trigger);
                    let allowed = !taken && !self.says_no;
                    let key = asked.trigger.clone().filter(|_| allowed);
                    self.kept.insert(asked.id.clone(), key);
                }
            }
            self.kept.retain(|id, _| asked.iter().any(|a| a.id == *id));
            let listed = self.kept.keys().cloned().collect();
            (!self.says_no).then_some(((), listed))
        }
    }

    fn apply(shortcuts: &mut Together<Kde>, wants: Wants) -> [bool; 2] {
        futures::executor::block_on(shortcuts.apply(&wants))
    }

    fn triggers(wants: Wants) -> [Option<String>; 2] {
        wants.map(|want| want.and_then(|want| trigger(want.chord)))
    }

    #[test]
    fn kde_has_the_keys_ardia_wants_after_every_change() {
        let choices = [None, Some(KEYS[0]), Some(KEYS[1]), Some(KEYS[2])];
        let all: Vec<Wants> = choices
            .into_iter()
            .flat_map(|little| choices.map(|search| (little, search)))
            .filter(|(little, search)| little.is_none() || little != search)
            .map(|(little, search)| wants(little, search))
            .collect();
        for first in &all {
            for second in &all {
                for third in &all {
                    let mut shortcuts = Together::new(Kde::default());
                    for want in [first, second, third] {
                        let bound = apply(&mut shortcuts, *want);
                        assert_eq!(
                            shortcuts.desktop.keys(),
                            triggers(*want),
                            "{first:?} {second:?} {third:?}"
                        );
                        assert_eq!(bound, want.map(|want| want.is_some()));
                    }
                }
            }
        }
    }

    #[test]
    fn a_key_set_in_the_desktops_settings_stays_until_that_shortcut_changes_in_ardia() {
        let mut shortcuts = Together::new(Kde::default());
        apply(&mut shortcuts, wants(Some('k'), Some('j')));
        shortcuts.desktop.set_by_hand(Search, 'u');
        let by_hand = trigger(chord('u'));

        let mut restarted = Together::new(shortcuts.desktop);
        apply(&mut restarted, wants(Some('k'), Some('j')));
        assert_eq!(restarted.desktop.keys()[Search.index()], by_hand);

        apply(&mut restarted, wants(Some('j'), Some('j')));
        assert_eq!(restarted.desktop.keys(), [trigger(chord('j')), by_hand]);

        apply(&mut restarted, wants(Some('j'), Some('k')));
        assert_eq!(
            restarted.desktop.keys(),
            [trigger(chord('j')), trigger(chord('k'))]
        );
    }

    #[test]
    fn a_refused_shortcut_stays_refused_until_its_key_changes() {
        let mut shortcuts = Together::new(Kde {
            says_no: true,
            ..Kde::default()
        });
        assert_eq!(
            apply(&mut shortcuts, wants(None, Some('j'))),
            [false, false]
        );
        let refused = shortcuts.desktop.kept.clone();
        apply(&mut shortcuts, wants(None, None));
        assert_eq!(shortcuts.desktop.kept, refused);

        shortcuts.desktop.says_no = false;
        assert_eq!(apply(&mut shortcuts, wants(None, Some('k'))), [false, true]);
        assert_eq!(
            shortcuts.desktop.keys()[Search.index()],
            trigger(chord('k'))
        );
    }
}
