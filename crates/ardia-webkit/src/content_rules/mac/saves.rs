use std::path::Path;

use ardia_content_rules::filter_files;
use ardia_content_rules::turns::Turns;
use ardia_content_rules::user_filters::{self, UserFilters};

use super::{MainThreadMarker, apply_all, on_main, reselect, with};

#[derive(Default)]
pub(super) struct InOrder {
    edits: Turns,
    user: Turns,
    pub(super) rejected: Turns,
    pub(super) settings: Turns,
}

pub(super) fn save_in_order(
    file: impl FnOnce(&mut InOrder) -> &mut Turns,
    write: impl FnOnce(&Path) + Send + 'static,
) {
    let (turn, base) = with(|b| (file(&mut b.turns).take(), b.base.clone()));
    if let Some(base) = base {
        std::thread::spawn(move || turn.run(|| write(&base)));
    }
}

pub fn user_filters_text(text: String) {
    if MainThreadMarker::new().is_none() {
        on_main(move || user_filters_text(text));
        return;
    }
    let edit = with(|b| b.turns.edits.take());
    let carried = crate::counted::carried();
    std::thread::spawn(move || {
        let _counting = carried.enter();
        let empty = text.trim().is_empty();
        let parsed = if empty {
            UserFilters::default()
        } else {
            user_filters::parse(&text)
        };
        on_main(move || {
            if edit.run(|| {}) {
                apply_edit(parsed);
            }
        });
    });
}

pub fn use_user_filters(parsed: UserFilters) {
    if with(|b| b.turns.edits.take()).run(|| {}) {
        apply_edit(parsed);
    }
}

fn apply_edit(parsed: UserFilters) {
    if with(|b| parsed.digest == b.user.digest) {
        return;
    }
    with(|b| {
        b.user_edited = true;
        b.user = parsed.clone();
    });
    save_in_order(
        |turns| &mut turns.user,
        move |base| filter_files::write(base, &parsed),
    );
    if with(|b| b.began) {
        reselect();
        apply_all();
    }
}
