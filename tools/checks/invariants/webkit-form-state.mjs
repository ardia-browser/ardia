import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const body = (file, name) => functionBody(production(read(`crates/${file}.rs`)), name) ?? "";
const mac = "webkit/src/page/macos";

test("closing and immediately reopening a WebKit tab wait for the hidden page's form state (#18226)", () => {
  assert.match(body(`${mac}/leaving`, "let_go_of_tab"), /form_state::save_on_close\(delegate\)[^]*tab\.take\(/);
  assert.match(body(`${mac}/lifecycle`, "retire"), /form_state::before_teardown[^]*complete_retire/);
  assert.match(body(`${mac}/lifecycle`, "open"), /form_state::pending_restore[^]*history_to_restore[^]*form_state::after[^]*begin_first_load/);
  assert.match(body(`${mac}/form_state`, "start"), /setHidden\(true\)[^]*on_main_after[^]*probe\(/);
  assert.match(body(`${mac}/form_state`, "probe"), /document\.hidden/);
  assert.match(body(`${mac}/form_state`, "finish"), /remove\([^]*live_history[^]*saved_lists::refresh[^]*waiters/);
});

test("both quit routes wait for WebKit before releasing the app or answering the system (#18226)", () => {
  const quit = "app/src/coordinator/quit";
  assert.match(body(quit, "quit_now"), /after_form_state[^]*ShellEffect::Quit/);
  assert.match(body(quit, "finish_quit_now"), /after_form_state[^]*is_saving_for[^]*saving::then_answer/);
  assert.match(body(`${mac}/form_state`, "after_form_state"), /web_shown_in_window[^]*start\([^]*PENDING[^]*after\(/);
});
