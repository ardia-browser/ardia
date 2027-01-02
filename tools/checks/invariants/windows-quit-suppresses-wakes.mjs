import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const dispatcherPath = "third_party/gpui/gpui_windows/src/dispatcher.rs";
const platformPath = "third_party/gpui/gpui_windows/src/platform.rs";

function checkWindowsQuitSuppressesWakes(source) {
  const dispatcher = production(source(dispatcherPath));
  assert.match(dispatcher, /\bpub\(crate\) fn post_quit\(&self\)/);
  assert.match(dispatcher, /\bpub\(crate\) fn repeat_quit\(&self\)/);
  assert.match(dispatcher, /\bpub\(crate\) fn resume_after_quit\(&self\)/);
  const dispatch = functionBody(dispatcher, "dispatch_on_main_thread") ?? "";
  assert.match(
    dispatch,
    /!self\.quit_posted\.load\(Ordering::SeqCst\)\s*&& !self\.wake_posted\.swap\(true, Ordering::SeqCst\)/,
  );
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
    /if self\.dispatcher\.quit_posted\.load\(Ordering::SeqCst\) \{\s*self\.dispatcher\.wake_posted\.store\(false, Ordering::SeqCst\);\s*return;\s*\}/,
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
      "!self.quit_posted.load(Ordering::SeqCst)\n                    && !self.wake_posted.swap(true, Ordering::SeqCst)",
      "!self.wake_posted.swap(true, Ordering::AcqRel)",
    ),
    changed(platformPath, "                self.inner.dispatcher.repeat_quit();\n", ""),
    changed(platformPath, "        self.inner.dispatcher.resume_after_quit();\n", ""),
    changed(platformPath, "dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(platformPath, "inner.dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(platformPath, "self.dispatcher.post_quit()", "unsafe { PostQuitMessage(0) }"),
    changed(
      platformPath,
      "        if self.dispatcher.quit_posted.load(Ordering::SeqCst) {\n            self.dispatcher.wake_posted.store(false, Ordering::SeqCst);\n            return;\n        }\n",
      "",
    ),
  ]) assert.throws(() => checkWindowsQuitSuppressesWakes(source), assert.AssertionError);
});
