import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../../apps/android/app/src/main/kotlin/com/ardia/android/browse/ElementZap.kt", import.meta.url), "utf8");
const hide = source.split('fun hide(selectors: List<String>): String = """')[1].split('"""')[0];

for (const latest of [null, ["flex", "important"], ["", ""], ["none", ""]]) {
  test("inline hiding restores " + (latest ? JSON.stringify(latest) : "the original display"), () => {
    let notify;
    let writes = 0;
    const style = {
      display: "grid",
      priority: "",
      getPropertyPriority() { return this.priority; },
      setProperty(name, value, priority) {
        writes++;
        this[name] = value;
        this.priority = priority;
      },
      removeProperty(name) { this.setProperty(name, "", ""); },
    };
    const element = { isConnected: true, style };
    const context = {
      window: {},
      document: {
        documentElement: {},
        querySelector: () => element,
        querySelectorAll: () => [element],
        getElementById: () => ({ remove() {} }),
      },
      MutationObserver: class {
        constructor(callback) { notify = () => callback([{ type: "attributes", target: element }]); }
        observe(root, options) { assert.ok(options.attributes && options.attributeFilter.includes("style")); }
        disconnect() {}
      },
    };
    const apply = selectors => runInNewContext(hide.replace("${jsArray(selectors)}", JSON.stringify(selectors)), context);
    apply([".ad"]);
    if (latest) style.setProperty("display", ...latest);
    notify();
    assert.deepEqual([style.display, style.priority], ["none", "important"]);
    const count = writes;
    notify();
    assert.equal(writes, count);
    apply([]);
    assert.deepEqual([style.display, style.priority], latest ?? ["grid", ""]);
  });
}
