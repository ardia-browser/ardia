use gpui::Keystroke;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKeyAction {
    Escape,
    EnterList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
}

pub const SEARCH_KEYS: [&str; 3] = ["escape", "down", "enter"];

pub fn plain_key(keystroke: &Keystroke) -> Option<&str> {
    let held = keystroke.modifiers;
    if held.platform || held.control || held.alt || held.shift || held.function {
        None
    } else {
        Some(keystroke.key.as_str())
    }
}

pub fn search_key_action(keystroke: &Keystroke) -> Option<SearchKeyAction> {
    match plain_key(keystroke)? {
        "escape" => Some(SearchKeyAction::Escape),
        "down" | "enter" => Some(SearchKeyAction::EnterList),
        _ => None,
    }
}

pub fn list_step(keystroke: &Keystroke) -> Option<Step> {
    match plain_key(keystroke)? {
        "up" => Some(Step::Up),
        "down" => Some(Step::Down),
        "left" => Some(Step::Left),
        "right" => Some(Step::Right),
        _ => None,
    }
}

pub fn deletes_item(keystroke: &Keystroke) -> bool {
    let held = keystroke.modifiers;
    held.platform
        && !held.control
        && !held.alt
        && !held.shift
        && !held.function
        && keystroke.key == "backspace"
}

pub fn opens_item(keystroke: &Keystroke) -> bool {
    matches!(plain_key(keystroke), Some("enter" | "space"))
}

pub fn cursor_step(cursor: Option<usize>, len: usize, columns: usize, step: Step) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let columns = columns.max(1);
    let Some(at) = cursor.filter(|at| *at < len) else {
        return Some(0);
    };
    let next = match step {
        Step::Down => at.saturating_add(columns),
        Step::Up => at.saturating_sub(columns),
        Step::Right if columns > 1 => at + 1,
        Step::Left if columns > 1 => at.saturating_sub(1),
        Step::Left | Step::Right => at,
    };
    if step == Step::Down && next >= len {
        let last_row_starts = (len - 1) / columns * columns;
        return Some(if at >= last_row_starts { at } else { len - 1 });
    }
    Some(next.min(len - 1))
}

pub fn rail_step(at: usize, len: usize, step: Step) -> usize {
    match step {
        Step::Down if at + 1 < len => at + 1,
        Step::Up => at.saturating_sub(1),
        _ => at.min(len.saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &'static str) -> Keystroke {
        Keystroke::parse(text).expect("a keystroke")
    }

    #[test]
    fn escape_clears_or_closes_and_plain_down_or_return_enter_the_list() {
        assert_eq!(
            search_key_action(&press("escape")),
            Some(SearchKeyAction::Escape)
        );
        assert_eq!(
            search_key_action(&press("down")),
            Some(SearchKeyAction::EnterList)
        );
        assert_eq!(
            search_key_action(&press("enter")),
            Some(SearchKeyAction::EnterList)
        );
    }

    #[test]
    fn text_editing_keys_stay_in_the_field() {
        for held in [
            "cmd-a",
            "cmd-left",
            "cmd-right",
            "alt-left",
            "shift-alt-right",
            "shift-down",
            "cmd-down",
            "cmd-backspace",
            "ctrl-a",
            "ctrl-e",
            "x",
        ] {
            assert_eq!(search_key_action(&press(held)), None, "{held}");
        }
    }

    #[test]
    fn every_key_the_field_asks_for_does_something() {
        for key in SEARCH_KEYS {
            assert!(search_key_action(&press(key)).is_some(), "{key}");
        }
    }

    #[test]
    fn a_key_held_with_a_modifier_is_not_plain() {
        assert_eq!(plain_key(&press("up")), Some("up"));
        for held in ["cmd-up", "ctrl-up", "alt-up", "shift-up"] {
            assert_eq!(plain_key(&press(held)), None, "{held}");
        }
    }

    #[test]
    fn the_cursor_moves_by_rows_and_columns_and_stays_inside() {
        assert_eq!(cursor_step(None, 5, 1, Step::Down), Some(0));
        assert_eq!(cursor_step(Some(0), 5, 1, Step::Down), Some(1));
        assert_eq!(cursor_step(Some(4), 5, 1, Step::Down), Some(4));
        assert_eq!(cursor_step(Some(0), 5, 1, Step::Up), Some(0));
        assert_eq!(cursor_step(Some(2), 5, 1, Step::Right), Some(2));
        assert_eq!(cursor_step(Some(0), 5, 2, Step::Down), Some(2));
        assert_eq!(cursor_step(Some(3), 5, 2, Step::Down), Some(4));
        assert_eq!(cursor_step(Some(4), 5, 2, Step::Down), Some(4));
        assert_eq!(cursor_step(Some(3), 5, 2, Step::Up), Some(1));
        assert_eq!(cursor_step(Some(1), 5, 2, Step::Right), Some(2));
        assert_eq!(cursor_step(Some(4), 5, 2, Step::Right), Some(4));
        assert_eq!(cursor_step(Some(0), 5, 2, Step::Left), Some(0));
        assert_eq!(cursor_step(Some(9), 5, 2, Step::Up), Some(0));
        assert_eq!(cursor_step(Some(0), 0, 2, Step::Down), None);
    }

    #[test]
    fn the_rail_steps_between_sections_and_stops_at_the_ends() {
        assert_eq!(rail_step(0, 4, Step::Down), 1);
        assert_eq!(rail_step(3, 4, Step::Down), 3);
        assert_eq!(rail_step(0, 4, Step::Up), 0);
        assert_eq!(rail_step(2, 3, Step::Up), 1);
    }

    #[test]
    fn return_and_space_open_the_cursor_item() {
        assert!(opens_item(&press("enter")));
        assert!(opens_item(&press("space")));
        assert!(!opens_item(&press("cmd-enter")));
    }
}
