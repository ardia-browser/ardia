use super::top_app_splits::{Stage, WHOLE, save_sidebar, stage};
use super::*;

fn compact(shot: &mut Shot, pane: &TabId) -> String {
    let split = shot
        .host
        .store()
        .snapshot()
        .split_of(pane.as_str())
        .expect("a split")
        .id
        .clone();
    shot.act(Action::SetSplitCompact {
        split: split.clone(),
        compact: true,
    });
    format!("compact-split:{}", split.as_str())
}

pub(super) fn shoot_compact_split_top_apps() {
    for appearance in ["light", "dark"] {
        let Stage {
            mut shot,
            apps,
            loose,
        } = stage(appearance);
        compact(&mut shot, &apps[2]);
        for (focus, label) in [
            (&apps[2], "chat-focused"),
            (&apps[4], "notes-focused"),
            (&loose[0], "other-page"),
        ] {
            shot.act(Action::ActivateTab { tab: focus.clone() });
            save_sidebar(&mut shot, &format!("compact-split-{appearance}-{label}"));
        }
    }
}

pub(super) fn film_a_compact_split_dragged_out() {
    let Stage {
        mut shot,
        apps,
        loose,
    } = stage("light");
    shot.act(Action::ActivateTab {
        tab: apps[2].clone(),
    });
    let card = compact(&mut shot, &apps[2]);
    let tile = bounds_of(&mut shot, &card).center();
    let target = row_centre(&mut shot, loose[1].as_str());
    let lifted = nudge(tile, 0.0, 12.0);
    let mut steps = vec![Step::Wait(20), Step::Down(tile), Step::Move(lifted)];
    steps.extend(path(lifted, target, 24));
    steps.push(Step::Wait(12));
    steps.push(Step::Up(target));
    steps.push(Step::Wait(45));
    drive(&mut shot, "compact-split-drag-out", steps, WHOLE, WHOLE);
}
