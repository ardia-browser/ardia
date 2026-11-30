import assert from "node:assert/strict";
import { test } from "node:test";
import { mount } from "../../test-hooks.mjs";

const { Dialog } = await import("./index.ts");

test("a dismiss-only sheet closes on Escape from its surface", () => {
  let closes = 0;
  const h = mount(() => Dialog({ width: "s", onDismiss: () => closes++ }));
  try {
    const surface = h.value.props.children[1];
    assert.ok(
      surface.props.keyDownEvents?.some((event) => event.key === "Escape"),
      "the surface opts into Escape",
    );
    surface.props.onKeyDown({ nativeEvent: { key: "Escape" } });
    assert.equal(closes, 1);
    surface.props.onKeyDown({ nativeEvent: { key: "Enter" } });
    assert.equal(closes, 1, "other keys do not dismiss");
  } finally {
    h.unmount();
  }
});
