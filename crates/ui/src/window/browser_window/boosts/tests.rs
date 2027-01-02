use super::*;
use gpui::Modifiers;

fn pressed(key: &str, modifiers: Modifiers) -> Keystroke {
    Keystroke {
        modifiers,
        key: key.into(),
        key_char: None,
        shift_consumed: false,
    }
}

#[test]
fn bare_brackets_step_the_zap_scope_and_shortcuts_with_brackets_pass_through() {
    let bare = Modifiers::none();
    assert_eq!(
        zap_key(&pressed("[", bare), true),
        Some(BoostMsg::StepZapIntensity(-1))
    );
    assert_eq!(
        zap_key(&pressed("]", bare), true),
        Some(BoostMsg::StepZapIntensity(1))
    );
    for held in [
        Modifiers::command(),
        Modifiers::control(),
        Modifiers::alt(),
        Modifiers::command_shift(),
    ] {
        assert_eq!(zap_key(&pressed("[", held), true), None);
        assert_eq!(zap_key(&pressed("]", held), true), None);
    }
}

#[test]
fn undo_is_taken_only_while_a_zap_can_be_undone() {
    let primary = keybindings::primary_modifiers();
    assert_eq!(
        zap_key(&pressed("z", primary), true),
        Some(BoostMsg::UndoZap)
    );
    assert_eq!(zap_key(&pressed("z", primary), false), None);
    assert_eq!(zap_key(&pressed("z", Modifiers::none()), true), None);
    let redo = Modifiers {
        shift: true,
        ..primary
    };
    assert_eq!(zap_key(&pressed("z", redo), true), None);
}
