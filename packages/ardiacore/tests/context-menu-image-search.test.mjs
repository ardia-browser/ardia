import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const menu = readFileSync(
  new URL("../../../engine/ardiacore/src/ardia/core/ac_context_menu.mm", import.meta.url),
  "utf8",
);
const between = (text, start, end) => {
  const from = text.indexOf(start);
  assert.ok(from >= 0, `${start} not found`);
  const to = text.indexOf(end, from + start.length);
  assert.ok(to >= 0, `${end} not found after ${start}`);
  return text.slice(from, to);
};

test("an http(s) image asks the app for its items and places them after Copy Image Address", () => {
  const add = between(menu, "  void AddImageItems() {", "\n  }\n");
  assert.match(add, /media_type != blink::mojom::ContextMenuDataMediaType::kImage/);
  assert.match(add, /!page\.src_url\.SchemeIsHTTPOrHTTPS\(\)/);
  assert.match(add, /contextMenuItemsForImage:base::SysUTF8ToNSString\(page\.src_url\.spec\(\)\)/);
  assert.match(add, /GetIndexOfCommandId\(IDC_CONTENT_CONTEXT_COPYIMAGELOCATION\)/);
});

test("the image items are added before Share Image… so it stays last in the group", () => {
  const build = between(menu, "  std::unique_ptr<RenderViewContextMenuBase> BuildMenu(", "\n  }\n");
  const image = build.indexOf("menu->AddImageItems();");
  const share = build.indexOf("menu->AddShareItems();");
  assert.ok(image >= 0 && share > image);
});

test("an image item's command carries the image address even when text is selected", () => {
  const text = between(menu, "  std::u16string HostItemText(size_t index) const {", "\n  }\n");
  assert.match(text, /if \(first_image_item_ && index >= \*first_image_item_\)/);
  assert.match(text, /base::UTF8ToUTF16\(params\(\)\.src_url\.spec\(\)\)/);
  assert.match(menu, /text:base::SysUTF16ToNSString\(HostItemText\(index\)\)/);
});
