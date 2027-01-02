use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use state::settings::Settings;
use state::shortcuts::{ShiftLayer, Shortcut, ShortcutMap, ShortcutSource};
use state::{BrowserState, ProfileId};

use super::{
    PageKeyReach, Platform, SAFE_MODE_COMMAND, bound_in_window, default_sources,
    handled_by_platform_on, hint_layer, is_reserved_on, keystrokes_on, resolve_bindings_on,
    safe_mode_keys_on, shifted_press_owners, with_shifted_symbols,
};

#[derive(Debug, PartialEq, Eq)]
struct PageKey {
    typed: String,
    id: String,
    reserved: bool,
    in_browser: bool,
    in_little_ardia: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PageKeyTable {
    keys: Vec<PageKey>,
    layer: ShiftLayer,
}

impl PageKeyTable {
    pub(super) fn new(platform: Platform, sources: &[ShortcutSource], map: &ShortcutMap) -> Self {
        let owners = shifted_press_owners(platform, sources, map);
        let mut keys = Vec::with_capacity(sources.len() * 2);
        for source in sources {
            let id = &source.id;
            let ours = !handled_by_platform_on(platform, id);
            let reserved = is_reserved_on(platform, id);
            let in_browser = ours && bound_in_window(platform, id, false);
            let in_little_ardia = ours && bound_in_window(platform, id, true);
            for shortcut in map.bindings(id) {
                for typed in keystrokes_on(platform, shortcut, map.layer()) {
                    let owned_elsewhere = owners
                        .iter()
                        .any(|(owned, owner)| *owned == typed && owner != id);
                    keys.push(PageKey {
                        typed,
                        id: id.clone(),
                        reserved,
                        in_browser: in_browser && !owned_elsewhere,
                        in_little_ardia: in_little_ardia && !owned_elsewhere,
                    });
                }
            }
        }
        Self {
            keys,
            layer: map.layer().clone(),
        }
    }

    pub(super) fn command(
        &self,
        keys: &[String],
        little_ardia: bool,
        reach: PageKeyReach,
    ) -> Option<&str> {
        with_shifted_symbols(keys, &self.layer)
            .iter()
            .find_map(|pressed| {
                self.keys.iter().find(|key| {
                    key.typed == *pressed
                        && (reach == PageKeyReach::Unhandled || key.reserved)
                        && if little_ardia {
                            key.in_little_ardia
                        } else {
                            key.in_browser
                        }
                })
            })
            .map(|key| key.id.as_str())
    }

    fn binds_one_of(&self, keys: &[String]) -> bool {
        self.keys.iter().any(|key| keys.contains(&key.typed))
    }
}

struct HeldTable {
    platform: Platform,
    layer: ShiftLayer,
    settings: Weak<Settings>,
    profile_order: Weak<Vec<ProfileId>>,
    table: Rc<PageKeyTable>,
}

impl HeldTable {
    fn answers(&self, platform: Platform, state: &BrowserState, layer: &ShiftLayer) -> bool {
        self.platform == platform
            && std::ptr::eq(self.settings.as_ptr(), Arc::as_ptr(&state.settings))
            && std::ptr::eq(
                self.profile_order.as_ptr(),
                Arc::as_ptr(&state.profile_order),
            )
            && self.layer == *layer
    }
}

thread_local! {
    static HELD_TABLE: RefCell<Option<HeldTable>> = const { RefCell::new(None) };
}

fn resolve_table(platform: Platform, state: &BrowserState, layer: &ShiftLayer) -> PageKeyTable {
    let sources = default_sources(platform, &state.profile_order);
    let map = resolve_bindings_on(&sources, &state.settings.shortcuts, layer);
    PageKeyTable::new(platform, &sources, &map)
}

fn table_for(platform: Platform, state: &BrowserState) -> Rc<PageKeyTable> {
    let layer = hint_layer(platform);
    HELD_TABLE.with_borrow_mut(|held| {
        if let Some(held) = held
            .as_ref()
            .filter(|held| held.answers(platform, state, &layer))
        {
            return Rc::clone(&held.table);
        }
        let table = Rc::new(resolve_table(platform, state, &layer));
        *held = Some(HeldTable {
            platform,
            layer,
            settings: Arc::downgrade(&state.settings),
            profile_order: Arc::downgrade(&state.profile_order),
            table: Rc::clone(&table),
        });
        table
    })
}

pub fn page_command_for_keys_on(
    platform: Platform,
    state: &BrowserState,
    keys: &[String],
    little_ardia: bool,
    reach: PageKeyReach,
) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    if !little_ardia
        && keys
            .iter()
            .any(|pressed| pressed.eq_ignore_ascii_case(safe_mode_keys_on(platform)))
    {
        return Some(SAFE_MODE_COMMAND.to_owned());
    }
    let table = table_for(platform, state);
    if let Some(command) = table.command(keys, little_ardia, reach) {
        return Some(command.to_owned());
    }
    let closes = platform == Platform::Linux
        && keys
            .iter()
            .any(|pressed| matches!(pressed.as_str(), "ctrl-f4" | "alt-f4"));
    (closes && !table.binds_one_of(keys)).then(|| "closeTab".to_owned())
}

pub fn is_default_key_on(platform: Platform, id: &str, keys: &[String]) -> bool {
    let layer = hint_layer(platform);
    default_sources(platform, &[])
        .iter()
        .filter(|source| source.id == id)
        .flat_map(|source| &source.keys)
        .any(|shortcut| types_one_of(platform, shortcut, &layer, keys))
}

fn types_one_of(
    platform: Platform,
    shortcut: &Shortcut,
    layer: &ShiftLayer,
    keys: &[String],
) -> bool {
    keystrokes_on(platform, shortcut, layer)
        .iter()
        .any(|typed| keys.contains(typed))
}

#[cfg(test)]
mod tests {
    use super::super::HINT_LAYER;
    use super::*;

    fn page_command_by_search(
        platform: Platform,
        sources: &[ShortcutSource],
        map: &ShortcutMap,
        keys: &[String],
        little_ardia: bool,
        reach: PageKeyReach,
    ) -> Option<String> {
        let owners = shifted_press_owners(platform, sources, map);
        let reserved: Vec<&ShortcutSource> = sources
            .iter()
            .filter(|source| {
                !handled_by_platform_on(platform, &source.id)
                    && (reach == PageKeyReach::Unhandled || is_reserved_on(platform, &source.id))
                    && bound_in_window(platform, &source.id, little_ardia)
            })
            .collect();
        with_shifted_symbols(keys, map.layer())
            .iter()
            .find_map(|pressed| {
                reserved
                    .iter()
                    .find(|source| {
                        let owned_elsewhere = owners
                            .iter()
                            .any(|(owned, owner)| owned == pressed && *owner != source.id);
                        !owned_elsewhere
                            && map.bindings(&source.id).iter().any(|shortcut| {
                                keystrokes_on(platform, shortcut, map.layer()).contains(pressed)
                            })
                    })
                    .map(|source| source.id.clone())
            })
    }

    const PLATFORMS: [Platform; 3] = [Platform::Mac, Platform::Windows, Platform::Linux];

    fn layers() -> [ShiftLayer; 3] {
        [
            ShiftLayer::us(),
            ShiftLayer::default(),
            ShiftLayer::from_keys([('7', '/'), ('+', '*'), (',', ';'), ('-', '_'), ('1', '!')]),
        ]
    }

    fn state_with(overrides: &[(&str, &str)], profiles: usize) -> BrowserState {
        let mut state = BrowserState::default();
        let settings = Arc::make_mut(&mut state.settings);
        for (id, glyphs) in overrides {
            let stored = Shortcut::parse_glyphs(glyphs)
                .map_or_else(|| vec![String::new()], |shortcut| shortcut.to_stored());
            settings.shortcuts.insert((*id).to_owned(), stored);
        }
        state.profile_order = Arc::new(
            (0..profiles)
                .map(|n| ProfileId::new(format!("p{n}")))
                .collect(),
        );
        state
    }

    #[test]
    fn the_table_runs_what_searching_every_shortcut_ran() {
        let states = [
            state_with(&[], 0),
            state_with(&[], 11),
            state_with(&[("newTab", ""), ("duplicateTab", "⌘T")], 2),
            state_with(&[("print", "⌘/"), ("findInPage", "⇧⌘7")], 2),
            state_with(&[("reload", "⌘F4"), ("std:copy:", "⌘W")], 2),
        ];
        let mut compared = 0;
        for (platform, state, layer) in PLATFORMS.into_iter().flat_map(|platform| {
            let states = states.iter();
            states.flat_map(move |state| layers().map(|layer| (platform, state, layer)))
        }) {
            let sources = default_sources(platform, &state.profile_order);
            let map = resolve_bindings_on(&sources, &state.settings.shortcuts, &layer);
            let table = PageKeyTable::new(platform, &sources, &map);
            let mut typed: Vec<String> = table.keys.iter().map(|key| key.typed.clone()).collect();
            typed
                .extend(["ctrl-shift-=", "ctrl-shift-7", "ctrl-shift-f4", "a", ""].map(Into::into));
            typed.sort();
            typed.dedup();
            let presses = typed
                .windows(2)
                .flat_map(|pair| [pair[..1].to_vec(), pair.to_vec()]);
            for keys in presses {
                for little in [false, true] {
                    for reach in [PageKeyReach::Reserved, PageKeyReach::Unhandled] {
                        compared += 1;
                        assert_eq!(
                            table.command(&keys, little, reach).map(str::to_owned),
                            page_command_by_search(platform, &sources, &map, &keys, little, reach),
                            "{keys:?} on {platform:?}, Little Ardia {little}, {reach:?}"
                        );
                    }
                }
            }
        }
        assert!(compared > 10_000, "only {compared} presses were compared");
    }

    #[test]
    fn a_second_key_reuses_the_table_the_first_one_resolved() {
        let state = state_with(&[("duplicateTab", "⌘T")], 2);
        for platform in PLATFORMS {
            let first = table_for(platform, &state);
            assert!(Rc::ptr_eq(&first, &table_for(platform, &state)));
            assert!(Rc::ptr_eq(&first, &table_for(platform, &state.clone())));
        }
    }

    #[test]
    fn every_two_changes_in_a_row_leave_no_stale_key() {
        type Change = fn(&mut BrowserState);
        let changes: [Change; 8] = [
            |state| {
                let keys = Shortcut::parse_glyphs("⌘T")
                    .expect("a shortcut")
                    .to_stored();
                Arc::make_mut(&mut state.settings)
                    .shortcuts
                    .insert("duplicateTab".to_owned(), keys);
            },
            |state| {
                Arc::make_mut(&mut state.settings)
                    .shortcuts
                    .insert("newTab".to_owned(), vec![String::new()]);
            },
            |state| Arc::make_mut(&mut state.settings).shortcuts.clear(),
            |state| state.settings = Arc::default(),
            |state| Arc::make_mut(&mut state.profile_order).push(ProfileId::new("added")),
            |state| Arc::make_mut(&mut state.profile_order).reverse(),
            |state| Arc::make_mut(&mut state.profile_order).truncate(1),
            |_| {
                let next = HINT_LAYER.with_borrow(|held| {
                    let at = layers().iter().position(|it| Some(it) == held.as_ref());
                    layers()[at.map_or(0, |at| (at + 1) % layers().len())].clone()
                });
                HINT_LAYER.set(Some(next));
            },
        ];
        let mut state = state_with(&[], 2);
        for platform in PLATFORMS {
            for first in changes {
                for second in changes {
                    for change in [first, second] {
                        change(&mut state);
                        let fresh = resolve_table(platform, &state, &hint_layer(platform));
                        assert_eq!(*table_for(platform, &state), fresh, "{platform:?}");
                    }
                }
            }
        }
        HINT_LAYER.set(None);
    }

    #[test]
    fn f4_keys_only_chromium_had_on_linux_still_close_the_page_unless_you_use_them() {
        let mut state = BrowserState::default();
        let command = |state: &BrowserState, platform, keys: &str, little, reach| {
            page_command_for_keys_on(platform, state, &[keys.to_owned()], little, reach)
        };
        for reach in [PageKeyReach::Reserved, PageKeyReach::Unhandled] {
            for keys in ["ctrl-f4", "alt-f4"] {
                let on = |platform, little| command(&state, platform, keys, little, reach);
                for little in [false, true] {
                    let ran = on(Platform::Linux, little);
                    assert_eq!(ran.as_deref(), Some("closeTab"), "{keys}");
                }
                assert_eq!(on(Platform::Windows, false), None, "{keys} on Windows");
            }
            for keys in ["ctrl-shift-f4", "f4", "alt-shift-f4", "close", "new"] {
                let ran = command(&state, Platform::Linux, keys, false, reach);
                assert_eq!(ran, None, "{keys}");
            }
        }
        let own = Shortcut::parse_glyphs("⌘F4").expect("a shortcut");
        std::sync::Arc::make_mut(&mut state.settings)
            .shortcuts
            .insert("duplicateTab".to_owned(), own.to_stored());
        let own = |reach| command(&state, Platform::Linux, "ctrl-f4", false, reach);
        assert_eq!(
            own(PageKeyReach::Reserved),
            None,
            "the page gets your own command's keys first, and no tab closes"
        );
        assert_eq!(
            own(PageKeyReach::Unhandled).as_deref(),
            Some("duplicateTab")
        );
        for (id, little) in [("std:copy:", false), ("duplicateTab", true)] {
            let mut state = BrowserState::default();
            let keys = Shortcut::parse_glyphs("⌘F4").expect("a shortcut");
            std::sync::Arc::make_mut(&mut state.settings)
                .shortcuts
                .insert(id.to_owned(), keys.to_stored());
            for reach in [PageKeyReach::Reserved, PageKeyReach::Unhandled] {
                let ran = command(&state, Platform::Linux, "ctrl-f4", little, reach);
                assert_eq!(ran, None, "{id} has the key, so no tab closes");
            }
        }
    }

    #[test]
    fn a_command_knows_its_own_default_keys() {
        let default = |id, keys: &str| is_default_key_on(Platform::Linux, id, &[keys.to_owned()]);
        assert!(default("print", "ctrl-p"));
        assert!(default("findInPage", "ctrl-f"));
        assert!(!default("print", "ctrl-t"));
        assert!(!default("print", "ctrl-f"));
        assert!(!default("nope", "ctrl-p"));
    }
}
