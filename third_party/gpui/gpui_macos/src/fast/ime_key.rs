use gpui::Keystroke;

pub(crate) fn printable(keystroke: &Keystroke) -> bool {
    let modifiers = keystroke.modifiers;
    !modifiers.control
        && !modifiers.function
        && !modifiers.platform
        && keystroke
            .key_char
            .as_ref()
            .is_some_and(|text| text.chars().all(|c| !c.is_control()))
}

pub(crate) fn ime_sees_key_first(
    keystroke: &Keystroke,
    focused_editor: impl FnOnce() -> bool,
) -> bool {
    !keystroke.modifiers.alt || focused_editor()
}

#[cfg(test)]
mod tests {
    use super::{ime_sees_key_first, printable};
    use gpui::{Keystroke, Modifiers};

    fn key(modifiers: Modifiers, key: &str, key_char: &str) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: Some(key_char.into()),
            shift_consumed: false,
        }
    }

    #[test]
    fn option_shortcuts_skip_the_ime_outside_editors() {
        assert!(ime_sees_key_first(
            &key(Modifiers::none(), "a", "a"),
            || false
        ));
        assert!(ime_sees_key_first(
            &key(Modifiers::shift(), "a", "A"),
            || false
        ));
        assert!(!ime_sees_key_first(
            &key(Modifiers::alt(), "g", "\u{a9}"),
            || false
        ));
        let shift_option = Modifiers {
            shift: true,
            alt: true,
            ..Modifiers::none()
        };
        assert!(!ime_sees_key_first(
            &key(shift_option, "o", "\u{d8}"),
            || false
        ));
    }

    #[test]
    fn a_focused_editor_gets_option_characters_and_dead_keys_first() {
        let alt = Modifiers::alt();
        for (base, text) in [("l", "@"), ("e", "€"), ("n", "")] {
            let stroke = key(alt, base, text);
            assert!(printable(&stroke));
            assert!(ime_sees_key_first(&stroke, || true));
        }
        let shifted = key(alt | Modifiers::shift(), "o", "Ø");
        assert!(printable(&shifted));
        assert!(ime_sees_key_first(&shifted, || true));
        for other in [
            Modifiers::command(),
            Modifiers::control(),
            Modifiers::function(),
        ] {
            assert!(!printable(&key(alt | other, "l", "@")));
        }
        assert!(!printable(&key(alt, "tab", "\t")));
        let mut delete = key(alt, "backspace", "");
        delete.key_char = None;
        assert!(!printable(&delete));
    }
}
