use ardia_state::model::ChallengeSolver;
use ardia_state::settings::SettingsPatch;
use gpui::{AnyElement, ParentElement, SharedString, Styled, div};

use super::SettingsWindowView;
use super::engines::{controls, tagged};
use crate::msg::Msg;
use crate::primitives::controls::{ButtonKind, PushButton, Segmented};
use crate::primitives::tokens::space;
use crate::scale::px;

pub fn challenge_solver_control(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let current = view.state.settings.challenge_solver;
    let passing = view.host.challenge_model("")["card"]["passing"]
        .as_bool()
        .unwrap_or(false);
    let mut options = vec![
        (ChallengeSolver::Off, "Off"),
        (ChallengeSolver::Helper, "Helper"),
    ];
    if passing {
        options.push((ChallengeSolver::Auto, "Auto"));
    }
    let selected = options
        .iter()
        .position(|(mode, _)| *mode == current)
        .unwrap_or(0);
    let emit = view.emit.clone();
    let segmented = options
        .iter()
        .fold(
            Segmented::new("choice:challengeSolver", selected, &p),
            |control, (_, label)| control.option(*label, None),
        )
        .on_select(move |index, window, cx| {
            if let Some((mode, _)) = options.get(index) {
                let key = match mode {
                    ChallengeSolver::Off => "off",
                    ChallengeSolver::Helper => "helper",
                    ChallengeSolver::Auto => "auto",
                };
                emit.send(
                    crate::settings::panes::patch(
                        SettingsPatch::new().set("challengeSolver", key.to_owned()),
                    ),
                    window,
                    cx,
                );
            }
        });
    controls(vec![tagged("challenge-solver", segmented)])
}

pub fn challenge_model_control(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let data = view.host.challenge_model("");
    let card = &data["card"];
    let status = data["status"]["state"].as_str().unwrap_or("absent");
    let name = card["name"].as_str().unwrap_or("Local challenge model");
    let params = card["params"].as_str().unwrap_or("");
    let license = card["license"].as_str().unwrap_or("");
    let passing = card["passing"].as_bool().unwrap_or(false);
    let gigabytes = card["bytes"].as_u64().unwrap_or(0) as f64 / 1_000_000_000.0;
    let detail = format!("{name} · {params} · {gigabytes:.2} GB");
    let tag = if passing { "Passing" } else { "Experimental" };
    let line = match status {
        "ready" => "Ready".to_owned(),
        "downloading" => "Downloading…".to_owned(),
        "failed" => format!(
            "Download failed: {}",
            data["status"]["reason"].as_str().unwrap_or("unknown")
        ),
        _ => "Not downloaded".to_owned(),
    };
    let emit = view.emit.clone();
    let action = if status == "ready" {
        PushButton::new("challenge-model-remove", "Remove", &p)
            .kind(ButtonKind::Plain)
            .on_click(emit.click(Msg::Command("challengeModel:remove".into())))
    } else {
        PushButton::new("challenge-model-download", "Download", &p)
            .kind(ButtonKind::Primary)
            .on_click(emit.click(Msg::Command("challengeModel:download".into())))
    };
    controls(vec![tagged(
        "challenge-model",
        div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .min_w(px(0.0))
            .child(SharedString::from(detail))
            .child(SharedString::from(format!(
                "{tag} · {license} · image stays on this Mac"
            )))
            .child(SharedString::from(line))
            .child(div().flex().flex_row().child(action)),
    )])
}
