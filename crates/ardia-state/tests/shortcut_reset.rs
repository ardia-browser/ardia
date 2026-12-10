mod common;

use ardia_state::actions::Action;
use ardia_state::settings::{SettingsPatch, ShortcutPreference};
use common::World;

#[test]
fn resetting_a_shortcut_also_drops_its_preference_and_keeps_the_others() {
    let mut w = World::new();
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set(
            "shortcutPreferences",
            serde_json::json!({ "newTab": "websites", "downloads": "ardia" }),
        ),
        from_sync: false,
    });
    w.act(Action::ResetShortcut {
        id: "newTab".into(),
    });
    let preferences = &w.state.settings.shortcut_preferences;
    assert!(!preferences.contains_key("newTab"));
    assert_eq!(
        preferences.get("downloads"),
        Some(&ShortcutPreference::Ardia)
    );
}
