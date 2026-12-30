import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

test("only Chromium can end the renderer of a silent page (#18917)", () => {
  const leaving = read("crates/app/src/coordinator/leaving.rs");
  assert.doesNotMatch(leaving, /ac_tasks_list|processes_of_only|end_child|SIGKILL|TerminateProcess/);
  assert.match(leaving, /TabCommand::EndSilentPage \{ document \}/);
  for (const os of ["unix", "windows"]) {
    assert.doesNotMatch(read(`crates/app/src/ending/${os}.rs`), /end_child|OpenProcess|SIGKILL/);
  }
  const bridge = read("engine/core/src/ardia/core/ac_tab_bridge.mm");
  assert.match(bridge, /leave_document_ = .*GetWeakDocumentPtr\(\)/);
  assert.match(bridge, /before_unload = dialog->is_before_unload_dialog\(\);\s+if \(before_unload\) \{\s+bridge->LeaveQuestionShown\(\);/);
  const shutdown = read("engine/core/src/ardia/core/ac_tab_bridge_leaving.mm");
  assert.match(shutdown, /FastShutdownIfPossible\(1, true\)/);
});

test("only a beforeunload dialog can suspend a silent tab's close deadline (#18467)", () => {
  const activation = production(read("crates/app/src/events_pump/activation.rs"));
  assert.doesNotMatch(activation, /leave_states|open_questions/);
  const leaving = production(read("crates/app/src/coordinator/leaving.rs"));
  assert.doesNotMatch(leaving, /ActivationRequested/);
  assert.match(leaving, /event_in_flight\(&EngineEvent::PageQuestionShown \{\s+tab: page,\s+before_unload: true,/);
});
