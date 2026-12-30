import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

test("icon arrivals never request full window redraws (#16898)", () => {
  const files = [
    "crates/app/src/icon_loader.rs",
    "crates/app/src/page_icons.rs",
    "crates/app/src/backdrop.rs",
    "crates/ui/src/primitives/favicon/data_uri.rs",
  ];
  const broadcasts = files.filter((file) =>
    /\.window_order\b|\.(?:touch|refresh|refresh_favicon_windows)\s*\(/.test(production(read(file))),
  );
  assert.deepEqual(broadcasts, [], "notify only the views waiting for this icon");
});
