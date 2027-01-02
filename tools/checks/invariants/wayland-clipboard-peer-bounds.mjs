import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const platformPath = "third_party/gpui/gpui_linux/src/linux/platform.rs";
const clipboardPath = "third_party/gpui/gpui_linux/src/linux/wayland/clipboard.rs";
const cosmicPath = "third_party/gpui/gpui_wgpu/src/cosmic_text_system.rs";

function checkClipboardPeerBounds(source) {
  const clipboard = production(source(clipboardPath));
  assert.doesNotMatch(
    clipboard,
    /\.insert_source\b[^;]*\.unwrap\s*\(/,
    "non-epollable Wayland clipboard fds must not panic on insert_source",
  );
  const sendBytes = functionBody(clipboard, "send_bytes_inner") ?? "";
  assert.match(sendBytes, /let Err\(InsertError \{ inserted, error \}\) = inserted else \{/);
  assert.match(sendBytes, /MAX_FALLBACK_SENDS/);
  assert.match(sendBytes, /std::thread::Builder::new\(\)/);
  assert.doesNotMatch(sendBytes, /background_executor/);
  assert.match(sendBytes, /write_all_until\(&mut fd, &bytes, deadline\)/);
  const readBytes = functionBody(clipboard, "read_bytes") ?? "";
  assert.match(readBytes, /if Instant::now\(\) >= deadline \{\s*return None;\s*\}/);
  assert.match(readBytes, /let requested = self\.inner\.receive_data\(/);
  assert.match(readBytes, /if !requested \{\s*return None;\s*\}/);
  assert.match(readBytes, /read_fd_up_to\(fd, MAX_PIPE_READ_BYTES, deadline\)/);
  const platform = production(source(platformPath));
  assert.doesNotMatch(platform, /\bfn read_fd_with_timeout\b/);
  const cosmic = production(source(cosmicPath));
  const fontMetrics = functionBody(cosmic, "font_metrics") ?? "";
  assert.match(fontMetrics, /state\.outline_top\(font_id, ch\)/);
  assert.match(fontMetrics, /height_of\(metrics\.cap_height, 'H'\)/);
  assert.match(fontMetrics, /height_of\(metrics\.x_height, 'x'\)/);
}

const changed = (target, from, to) => {
  const original = read(target);
  assert.ok(original.includes(from), `${target} still has ${from}`);
  const mutated = original.replace(from, to);
  return (path) => (path === target ? mutated : read(path));
};

test("Wayland clipboard transfers stay bounded and fall back off epoll, and old OS/2 fonts measure outlines", () => {
  checkClipboardPeerBounds(read);
  for (const source of [
    changed(
      clipboardPath,
      "        let Err(InsertError { inserted, error }) = inserted else {\n            return None;\n        };",
      "        inserted.unwrap();",
    ),
    changed(
      clipboardPath,
      "(count < MAX_FALLBACK_SENDS).then_some(count + 1)",
      "Some(count + 1)",
    ),
    changed(
      clipboardPath,
      "std::thread::Builder::new()",
      "self.background_executor.spawn()",
    ),
    changed(
      clipboardPath,
      "write_all_until(&mut fd, &bytes, deadline)",
      "Ok(fd.write_all(&bytes)?)",
    ),
    changed(
      clipboardPath,
      "        if Instant::now() >= deadline {\n            return None;\n        }\n",
      "",
    ),
    changed(
      clipboardPath,
      "        if !requested {\n            return None;\n        }\n",
      "",
    ),
    changed(
      clipboardPath,
      "match read_fd_up_to(fd, MAX_PIPE_READ_BYTES, deadline) {",
      "match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {",
    ),
    changed(
      platformPath,
      "pub(super) const MAX_PIPE_READ_BYTES: usize = 512 * 1024 * 1024;",
      "pub(super) fn read_fd_with_timeout() {}",
    ),
    changed(
      cosmicPath,
      "let cap_height = height_of(metrics.cap_height, 'H');",
      "let cap_height = metrics.cap_height;",
    ),
  ]) assert.throws(() => checkClipboardPeerBounds(source), assert.AssertionError);
});
