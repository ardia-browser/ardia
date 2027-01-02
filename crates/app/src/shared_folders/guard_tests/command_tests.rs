use super::startup_tests::refusal;
use super::*;
use crate::control_methods::runnable_command;
use crate::menu_bridge::CommandOutcome;
use state::commands::Command;

const RUN_BY_THE_WINDOW: &[&str] = &[
    "clearRecentlyClosed",
    "focusCommandBar",
    "closeDuplicateTabs",
    "findInPage",
    "showHiddenElements",
    "togglePinnedFold",
    "useSelectionForFind",
    "findAndReplace",
    "jumpToSelection",
    "toggleAddressBar",
    "zoomReset",
    "zoomIn",
    "zoomOut",
    "bookmarkPage",
    "toggleAdaptiveDarkModeForSite",
    "toggleBookmarksBar",
    "tidyPins",
    "sortTabs",
    "searchTabs",
    "keyboardShortcuts",
    "addExtension",
    "manageExtensions",
];

fn folder(mac: &Mac) -> (Vec<LocalEntry>, Vec<String>) {
    let s = mac.app.store.snapshot();
    let Place::Shown(group) = folder_place(&s, &ProfileId::new("default"), &mac.key) else {
        panic!("the folder left the sidebar");
    };
    let members = s.groups[&group].tab_ids.iter();
    let members = members.filter(|id| s.tabs[*id].url != sf::EMPTY_FOLDER_URL);
    let mut keys: Vec<_> = members.map(|id| s.tabs[id].pin_key().to_owned()).collect();
    keys.sort();
    let entries = sf::local_folder(&s, &group, &HashMap::new()).unwrap();
    (entries.entries, keys)
}

fn show(mac: &Mac, tab: &state::TabId) {
    let action = Action::ActivateTab { tab: tab.clone() };
    mac.app.dispatch_action(action).unwrap();
    mac.pump();
}

fn local_tab(mac: &Mac, url: &str) -> state::TabId {
    let made = mac.app.answer_control("new_tab", &json!({ "url": url }));
    mac.pump();
    state::TabId::new(made.unwrap()["tab"].as_str().unwrap())
}

const CHANGE_THE_FOLDER: &[&str] = &[
    "openSplitPane",
    "openSplitPaneBelow",
    "togglePin",
    "togglePinnedRow",
    "newTabInGroup",
    "newGroupWithTabs",
    "moveTabDown",
    "closeTabGroup",
];

#[test]
fn commands_that_regroup_pin_move_or_split_leave_a_shared_folder_alone() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("command-writes", true);
    let local = local_tab(&mac, "https://local.example/");
    let [first, second] = [0, 1].map(|at| mac.members[at].clone());
    show(&mac, &first);
    let before = folder(&mac);
    let check = |loading| {
        for (method, params) in [
            ("splits.create", json!({ "tabs": [first, local] })),
            ("splits.create", json!({ "tabs": [local, first] })),
            ("splits.create", json!({ "tabs": [first, second] })),
            ("close_tab", json!({ "tab": first })),
        ] {
            let answer = mac.app.answer_control(method, &params);
            assert_eq!(folder(&mac), before, "{method} {params}");
            refusal(answer.unwrap_err(), loading, method);
        }
        for command in [
            "togglePin",
            "togglePinnedRow",
            "moveTabDown",
            "newGroupWithTabs",
            "openSplitPane",
            "openSplitPaneBelow",
            "newTabInGroup",
        ] {
            for method in ["run", "eval_command"] {
                let answer = mac
                    .app
                    .answer_control(method, &json!({ "command": command }));
                assert_eq!(folder(&mac), before, "{method} {command}");
                refusal(answer.unwrap_err(), loading, command);
            }
        }
    };
    check(true);
    held.unwrap().let_go();
    mac.pump_until(Mac::bound);
    check(false);
    for (method, params) in [
        ("run", json!({ "command": "togglePin", "tab": local })),
        ("new_tab", json!({})),
        ("tabs.duplicate", json!({ "tab": first })),
        ("run", json!({ "command": "newTab" })),
        ("close_tab", json!({ "tab": local })),
    ] {
        show(&mac, &first);
        mac.app.answer_control(method, &params).unwrap();
        mac.pump();
        assert_eq!(folder(&mac), before, "{method} {params}");
    }
    mac.app.begin_shutdown();
}

#[test]
fn a_person_still_changes_a_shared_folder_from_the_sidebar() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("person-writes", false);
    mac.pump_until(Mac::bound);
    let tab = mac.members[0].clone();
    show(&mac, &tab);
    let refused = mac
        .app
        .answer_control("run", &json!({ "command": "moveTabDown" }));
    refusal(refused.unwrap_err(), false, "moveTabDown");
    let before = folder(&mac);
    mac.app.run_command("moveTabDown", None).unwrap();
    assert_ne!(folder(&mac), before);
    mac.app.begin_shutdown();
}

#[test]
fn a_selection_that_holds_a_shared_link_is_not_grouped_from_a_local_tab() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("command-selection", false);
    mac.pump_until(Mac::bound);
    let local = local_tab(&mac, "https://local.example/");
    show(&mac, &local);
    let window = mac.app.store.snapshot().tabs[&local].window_id.clone();
    let select = |tabs: Vec<state::TabId>| {
        let window = window.clone();
        mac.app
            .dispatch_action(Action::SelectTabs { window, tabs })
            .unwrap();
    };
    let before = folder(&mac);
    let run = || {
        mac.app
            .answer_control("run", &json!({ "command": "newGroupWithTabs" }))
    };
    select(vec![local.clone(), mac.members[1].clone()]);
    refusal(run().unwrap_err(), false, "newGroupWithTabs");
    assert_eq!(folder(&mac), before);
    select(vec![local]);
    run().unwrap();
    assert_eq!(folder(&mac), before);
    mac.app.begin_shutdown();
}

#[test]
fn no_runnable_command_changes_a_shared_folder() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut by_window = Vec::new();
    let mut refused = Vec::new();
    let runs = Command::ALL.iter().flat_map(|command| {
        let variants = command.spec().variants.iter().map(|v| Some(v.arg));
        std::iter::once(None)
            .chain(variants)
            .map(|arg| (command.id(), arg))
    });
    for (command, arg) in runs {
        if runnable_command(command).is_err() {
            continue;
        }
        let (mac, _) = mac("command-sweep", false);
        mac.pump_until(Mac::bound);
        let twin = mac.app.store.snapshot().tabs[&mac.members[0]].url.clone();
        local_tab(&mac, &twin);
        mac.app
            .answer_control(
                "windows.create",
                &json!({ "url": "https://other.example/" }),
            )
            .unwrap();
        mac.pump();
        let window = mac.app.store.snapshot().tabs[&mac.members[0]]
            .window_id
            .clone();
        mac.app
            .dispatch_action(Action::FocusWindow { window })
            .unwrap();
        show(&mac, &mac.members[0]);
        let before = folder(&mac);
        let ran = crate::control_ops::shared_folders::guarding(|| {
            mac.app
                .run_command(command, arg)
                .map_err(|problem| crate::ipc::ControlError::new("failed", problem))
        });
        assert_eq!(folder(&mac), before, "{command} {arg:?}: {ran:?}");
        if ran.as_ref().is_err_and(|problem| problem.code == "refused") {
            refused.push(command);
        }
        if matches!(ran, Ok(CommandOutcome::ForUi)) {
            by_window.push(command);
        }
        mac.app.begin_shutdown();
    }
    by_window.dedup();
    refused.dedup();
    assert_eq!(refused, CHANGE_THE_FOLDER);
    assert_eq!(
        by_window, RUN_BY_THE_WINDOW,
        "a command the window runs later needs its action in run_by_window when it can change a folder"
    );
}

#[test]
fn a_clone_kept_in_a_shared_folder_outlives_the_session_that_made_it() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("command-clone", false);
    mac.pump_until(Mac::bound);
    let clone = |kept: bool| {
        let params = json!({ "tab": mac.members[0], "preserveState": false });
        let made = mac.app.answer_control("tabs.clone", &params).unwrap();
        let tab = state::TabId::new(made["tabId"].as_str().unwrap());
        if kept {
            let (group, tabs) = (mac.group.clone(), vec![tab.clone()]);
            mac.app
                .dispatch_action(Action::AddToGroup { group, tabs })
                .unwrap();
        }
        show(&mac, &tab);
        let page = mac.app.engine_tab(&tab).expect("a live clone");
        let before = folder(&mac);
        let closed = mac
            .app
            .answer_control("tabs.closeClone", &json!({ "tab": tab }));
        let agreed = mac.app.bridge.lock().leave_states.contains_key(&page);
        assert!(!kept || !agreed, "the page no longer asks before it closes");
        mac.pump();
        assert_eq!(folder(&mac), before);
        closed
    };
    assert_eq!(clone(true).unwrap_err().code, "refused");
    assert_eq!(clone(false).unwrap()["closed"], true);
    mac.app.begin_shutdown();
}

#[test]
fn a_command_the_window_runs_later_is_checked_again_when_it_runs() {
    use ui::UiHost as _;
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, _) = mac("command-late", false);
    mac.pump_until(Mac::bound);
    let local = local_tab(&mac, "https://local.example/");
    show(&mac, &local);
    let window = mac.app.store.snapshot().tabs[&local].window_id.clone();
    let handed = || {
        let s = mac.app.store.snapshot();
        s.window(window.as_str()).unwrap().chrome.popover.clone()
    };
    let popover = |name: &str| Some(state::windows::Popover::Custom(name.into()));
    mac.app
        .answer_control("run", &json!({ "command": "newTabInGroup" }))
        .unwrap();
    assert_eq!(handed(), popover("command:cli/newTabInGroup"));
    mac.app
        .answer_control("run", &json!({ "command": "findInPage" }))
        .unwrap();
    assert_eq!(handed(), popover("command:findInPage"));
    show(&mac, &mac.members[0]);
    let before = folder(&mac);
    let add = || {
        mac.app.dispatch(Action::AddToGroup {
            group: mac.group.clone(),
            tabs: vec![local.clone()],
        })
    };
    mac.app.guarding_shared_folders(&mut || add());
    assert_eq!(folder(&mac), before);
    mac.app.run_command("newTabInGroup", None).unwrap();
    assert_eq!(handed(), popover("command:newTabInGroup"));
    add();
    assert_ne!(folder(&mac), before, "a person can still add it");
    mac.app.begin_shutdown();
}
