import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const quitWakePath = "third_party/gpui/gpui_windows/src/quit_wake.rs";
const dispatcherPath = "third_party/gpui/gpui_windows/src/dispatcher.rs";
const platformPath = "third_party/gpui/gpui_windows/src/platform.rs";

function checkWindowsQuitSuppressesWakes(source) {
  const quitWake = production(source(quitWakePath));
  assert.match(quitWake, /\bpub\(crate\) fn mark_quit_posted\(/);
  assert.match(quitWake, /\bpub\(crate\) fn should_repeat_quit\(/);
  assert.match(quitWake, /\bpub\(crate\) fn dispatch_allowed\(/);
  assert.match(quitWake, /\bpub\(crate\) fn claim_wake\(/);
  assert.match(quitWake, /\bpub\(crate\) fn clear_wake\(/);
  assert.match(quitWake, /\bpub\(crate\) fn allow_repost_foreground_tasks\(/);
  assert.match(quitWake, /\bpub\(crate\) fn take_resume_wake\(/);

  const dispatcher = production(source(dispatcherPath));
  const postQuitBody = functionBody(dispatcher, "post_quit") ?? "";
  assert.match(postQuitBody, /crate::quit_wake::mark_quit_posted\(&self\.quit_posted\)/);
  const repeatBody = functionBody(dispatcher, "repeat_quit") ?? "";
  assert.match(repeatBody, /crate::quit_wake::should_repeat_quit\(&self\.quit_posted\)/);
  const resumeBody = functionBody(dispatcher, "resume_after_quit") ?? "";
  assert.match(
    resumeBody,
    /crate::quit_wake::take_resume_wake\(&self\.quit_posted, &self\.wake_posted\)/,
  );
  assert.match(resumeBody, /crate::quit_wake::clear_wake\(&self\.wake_posted\)/);
  const dispatch = functionBody(dispatcher, "dispatch_on_main_thread") ?? "";
  assert.match(
    dispatch,
    /crate::quit_wake::dispatch_allowed\(&self\.quit_posted\)\s*&& crate::quit_wake::claim_wake\(&self\.wake_posted\)/,
  );
  assert.match(dispatch, /crate::quit_wake::clear_wake\(&self\.wake_posted\)/);

  const platform = production(source(platformPath));
  const runBody = functionBody(platform, "run") ?? "";
  const repeatAt = runBody.indexOf("self.inner.dispatcher.repeat_quit();");
  const getMsgAt = runBody.indexOf("GetMessageW(&mut msg, None, 0, 0)");
  const resumeAt = runBody.indexOf("self.inner.dispatcher.resume_after_quit();");
  assert.ok(repeatAt >= 0 && getMsgAt > repeatAt && resumeAt > getMsgAt);
  const quitBody = functionBody(platform, "quit") ?? "";
  assert.match(quitBody, /dispatcher\.post_quit\(\)/);
  const restartBody = functionBody(platform, "restart") ?? "";
  assert.match(restartBody, /inner\.dispatcher\.post_quit\(\)/);
  const endSessionBody = functionBody(platform, "handle_end_session") ?? "";
  assert.match(endSessionBody, /self\.dispatcher\.post_quit\(\)/);
  const repostBody = functionBody(platform, "repost_foreground_tasks") ?? "";
  assert.match(
    repostBody,
    /if !crate::quit_wake::allow_repost_foreground_tasks\(\s*&self\.dispatcher\.quit_posted,\s*&self\.dispatcher\.wake_posted,\s*\)\s*\{\s*return;\s*\}/,
  );
}

const changed = (target, from, to) => {
  const original = read(target);
  assert.ok(original.includes(from), `${target} still has ${from}`);
  const mutated = original.replace(from, to);
  return (path) => (path === target ? mutated : read(path));
};

test("Windows quit suppresses foreground wake reposts until the message loop exits", () => {
  checkWindowsQuitSuppressesWakes(read);
  for (const source of [
    changed(
      dispatcherPath,
      "if crate::quit_wake::dispatch_allowed(&self.quit_posted)\n                    && crate::quit_wake::claim_wake(&self.wake_posted)",
      "if crate::quit_wake::claim_wake(&self.wake_posted)",
    ),
    changed(
      dispatcherPath,
      "crate::quit_wake::mark_quit_posted(&self.quit_posted);",
      "",
    ),
    changed(
      dispatcherPath,
      "crate::quit_wake::should_repeat_quit(&self.quit_posted)",
      "false",
    ),
    changed(
      dispatcherPath,
      "crate::quit_wake::take_resume_wake(&self.quit_posted, &self.wake_posted)",
      "false",
    ),
    changed(platformPath, "                self.inner.dispatcher.repeat_quit();\n", ""),
    changed(platformPath, "        self.inner.dispatcher.resume_after_quit();\n", ""),
    changed(platformPath, "dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(platformPath, "inner.dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(platformPath, "self.dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(
      platformPath,
      "        if !crate::quit_wake::allow_repost_foreground_tasks(\n            &self.dispatcher.quit_posted,\n            &self.dispatcher.wake_posted,\n        ) {\n            return;\n        }\n",
      "",
    ),
  ]) assert.throws(() => checkWindowsQuitSuppressesWakes(source), assert.AssertionError);
});
