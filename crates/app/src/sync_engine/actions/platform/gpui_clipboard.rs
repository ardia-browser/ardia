use std::sync::mpsc::Receiver;

use super::ActionContext;
use crate::coordinator::ShellEffect;
use crate::shell::PlatformEffect;
use crate::sync_engine::host::MAIN_TIMEOUT;
use crate::sync_engine::recovery_kit;

pub fn copy_concealed(engine: &ActionContext, text: &str) -> bool {
    copied(engine, PlatformEffect::copy_concealed(text))
}

pub fn copy_file(engine: &ActionContext, kit: recovery_kit::TempKit) -> bool {
    copied(engine, PlatformEffect::copy_concealed_file(kit))
}

fn copied(engine: &ActionContext, (copy, copied): (PlatformEffect, Receiver<bool>)) -> bool {
    engine.on_main(move |app| app.effect(ShellEffect::Platform(copy)));
    engine
        .host()
        .answer_unless_quitting(&copied, MAIN_TIMEOUT)
        .unwrap_or(false)
}
