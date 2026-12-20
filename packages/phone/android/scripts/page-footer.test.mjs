import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

const pageLook = readFileSync(new URL("../src/main/assets/ardia-browser/page-look.js", import.meta.url), "utf8");
const withClearance = dp => `${pageLook}(${dp})`;

test("fixed buttons between bottom probes reserve toolbar space", () => {
  const body = { innerText: "Checkout", dataset: {}, boxShadow: "none" };
  for (const [width, left] of [[400, 128], [400, 228], [390, 173], [768, 300]]) {
    const button = {
      parentElement: body, position: "fixed", matches: selector => selector.includes("button"),
      getBoundingClientRect: () => ({ top: 740, bottom: 784, height: 44, width: 44, left, right: left + 44 }),
    };
    const document = {
      body, documentElement: { scrollHeight: 1800 }, querySelectorAll: () => [],
      getElementById: () => null,
      elementsFromPoint: (x, y) => x >= left && x < left + 44 && y >= 740 && y < 784 ? [button, body] : [body],
    };
    const window = { innerWidth: width, innerHeight: 800 };
    const result = JSON.parse(vm.runInNewContext(withClearance(0), { window, document, getComputedStyle: node => node }));
    assert.equal(result.bottomBar, true, `width=${width}, left=${left}`);
  }
});
