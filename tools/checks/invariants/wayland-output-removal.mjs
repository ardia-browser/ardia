import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Wayland forgets a removed output in each window before notifying display observers", () => {
  const client = production(read("third_party/gpui/gpui_linux/src/linux/wayland/client.rs"));
  const removal = client.slice(client.indexOf("wl_registry::Event::GlobalRemove"));
  const notification = removal.indexOf("this.report_displays_changed()");
  assert.ok(notification > 0);
  assert.match(removal.slice(0, notification), /drop\(state\);\s*for window in windows \{\s*window\.handle_output_changed\(&id, None\);/);
});
