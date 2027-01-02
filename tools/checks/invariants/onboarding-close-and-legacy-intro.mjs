import assert from "node:assert/strict";
import { test } from "node:test";
import { app, block, production, read } from "../../../scripts/lib/gpui-source.mjs";

function checkLegacyIntroSkip(onboardingLaunch, boot) {
  const ofStep = block(
    onboardingLaunch,
    /pub fn of_step\([^{]+\{([\s\S]*?)\n    \}/,
    "SavedOnboarding::of_step",
  );
  assert.match(ofStep, /at_intro:\s*step\.is_none\(\)/);
  assert.doesNotMatch(ofStep, /"intro"/);
  const ofRecord = block(
    onboardingLaunch,
    /pub fn of_record\([^{]+\{([\s\S]*?)\n    \}/,
    "SavedOnboarding::of_record",
  );
  assert.match(ofRecord, /Self::of_step\(record\.completed,\s*record\.step\.as_deref\(\)\)/);
  assert.match(
    boot,
    /SavedOnboarding::of_step\(\s*doc\.completed\(\),\s*doc\.step\.as_deref\(\),?\s*\)/,
  );
  assert.doesNotMatch(boot, /step == "intro"/);
}

function checkFirstSetupDismissAndFlush(utility, shellMod, launch, extras, shutdown, doc) {
  const showUtility = block(
    utility,
    /pub\(super\) fn show_utility\([^{]+\{([\s\S]*?)\n    \}\n\}/,
    "Shell::show_utility",
  );
  assert.match(showUtility, /downcast::<ui::onboarding::OnboardingWindowView>\(\)/);
  assert.match(showUtility, /!view\.flow\(\)\.redo/);
  assert.match(showUtility, /self\.coordinator\s*\.first_setup_window_opened\(handle\.window_id\(\)\)/);

  const watchClosed = block(
    shellMod,
    /fn watch_closed_windows\([^{]+\{([\s\S]*?)\n\}/,
    "watch_closed_windows",
  );
  const dismissedAt = watchClosed.indexOf("coordinator.first_setup_window_closed(closed);");
  const ranOutAt = watchClosed.indexOf("ShellEffect::WindowsRanOut");
  assert.ok(dismissedAt >= 0 && ranOutAt >= 0 && dismissedAt < ranOutAt);

  const opened = block(
    launch,
    /pub\(crate\) fn first_setup_window_opened\([^{]+\{([\s\S]*?)\n    \}/,
    "first_setup_window_opened",
  );
  assert.match(opened, /\.insert\(window\)/);
  assert.match(opened, /advance_legacy_intro/);

  const closed = block(
    launch,
    /pub\(crate\) fn first_setup_window_closed\([^{]+\{([\s\S]*?)\n    \}/,
    "first_setup_window_closed",
  );
  assert.match(closed, /\.remove\(&closed\)/);
  assert.match(closed, /shutting_down\.load\(Ordering::Acquire\)/);
  assert.match(closed, /mark_dismissed/);

  const stopExtras = block(
    extras,
    /pub\(crate\) fn stop_extras_here\([^{]+\{([\s\S]*?)\n    \}/,
    "stop_extras_here",
  );
  assert.match(stopExtras, /self\.onboarding_writes\.flush_by\(deadline\)/);
  assert.match(stopExtras, /onboarding_ended\s*&&/);

  const drain = block(
    shutdown,
    /fn persist_and_stop_by\(([\s\S]*?)\n\}/,
    "persist_and_stop_by",
  );
  const flushAt = drain.indexOf("coordinator.onboarding_writes.flush_by(deadline)");
  const closeFolderAt = drain.indexOf("close_files_by(deadline)");
  const sendAt = drain.lastIndexOf("done.send(");
  assert.ok(flushAt >= 0 && closeFolderAt >= 0 && sendAt >= 0 && flushAt < closeFolderAt && flushAt < sendAt);
  assert.match(drain, /\.and\(Settled::of\(onboarding,\s*true\)\)/);

  const advance = block(
    doc,
    /pub fn advance_legacy_intro\([^{]+\{([\s\S]*?)\n\}/,
    "advance_legacy_intro",
  );
  assert.match(advance, /!doc\.completed\(\)/);
  assert.match(advance, /is_none_or\(\|step\| step == "intro"\)/);
  assert.match(advance, /doc\.step = Some\("source"\.to_owned\(\)\)/);

  const dismiss = block(
    doc,
    /pub fn mark_dismissed\([^{]+\{([\s\S]*?)\n\}/,
    "mark_dismissed",
  );
  assert.match(dismiss, /doc\.completed_at = Some\(now\)/);
  assert.match(dismiss, /is_none_or\(\|step\| step == "intro"\)/);
  assert.match(dismiss, /doc\.step = Some\("source"\.to_owned\(\)\)/);
}

test("closing first setup dismisses onboarding and legacy intro records never replay (#20773)", () => {
  const onboardingLaunch = production(read(`${app}/onboarding_launch.rs`));
  const boot = production(read(`${app}/boot.rs`));
  const utility = production(read(`${app}/shell/utility.rs`));
  const shellMod = production(read(`${app}/shell/mod.rs`));
  const launch = production(read(`${app}/coordinator/launch.rs`));
  const extras = production(read(`${app}/coordinator/quit/extras.rs`));
  const shutdown = production(read(`${app}/boot/shutdown.rs`));
  const doc = production(read(`${app}/onboarding_doc.rs`));

  checkLegacyIntroSkip(onboardingLaunch, boot);
  checkFirstSetupDismissAndFlush(utility, shellMod, launch, extras, shutdown, doc);

  assert.throws(() =>
    checkLegacyIntroSkip(
      onboardingLaunch.replace("at_intro: step.is_none()", 'at_intro: step.is_none_or(|step| step == "intro")'),
      boot,
    ),
  );
  assert.throws(() =>
    checkLegacyIntroSkip(
      onboardingLaunch,
      boot.replace(
        "SavedOnboarding::of_step(doc.completed(), doc.step.as_deref())",
        'SavedOnboarding { completed: doc.completed(), at_intro: doc.step.as_deref().is_none_or(|step| step == "intro") }',
      ),
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility.replace(".downcast::<ui::onboarding::OnboardingWindowView>()", ".downcast::<()>()"),
      shellMod,
      launch,
      extras,
      shutdown,
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod
        .replace("        coordinator.first_setup_window_closed(closed);\n", "")
        .replace(
          "        if cx.windows().is_empty() {\n            coordinator.effect(ShellEffect::WindowsRanOut);\n        }",
          "        if cx.windows().is_empty() {\n            coordinator.effect(ShellEffect::WindowsRanOut);\n        }\n        coordinator.first_setup_window_closed(closed);",
        ),
      launch,
      extras,
      shutdown,
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch.replace("self.first_setup_windows.lock().insert(window);", "*self.first_setup_windows.lock() = Some(window);"),
      extras,
      shutdown,
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch.replace("if self.shutting_down.load(Ordering::Acquire) {\n            return;\n        }", ""),
      extras,
      shutdown,
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch,
      extras.replace("let onboarding_ended = self.onboarding_writes.flush_by(deadline);", "let onboarding_ended = true;"),
      shutdown,
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch,
      extras,
      shutdown
        .replace(
          "    let onboarding = during(Step::StateFiles, || {\n        coordinator.onboarding_writes.flush_by(deadline)\n    });\n",
          "",
        )
        .replace(
          "    coordinator.stop_extras_here(deadline);",
          "    let onboarding = during(Step::StateFiles, || {\n        coordinator.onboarding_writes.flush_by(deadline)\n    });\n    coordinator.stop_extras_here(deadline);",
        ),
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch,
      extras,
      shutdown.replace("        .and(Settled::of(onboarding, true))\n", ""),
      doc,
    ),
  );
  assert.throws(() =>
    checkFirstSetupDismissAndFlush(
      utility,
      shellMod,
      launch,
      extras,
      shutdown,
      doc.replace(
        "if doc.completed_at.is_none() {\n            doc.completed_at = Some(now);\n        }",
        "",
      ),
    ),
  );
});
