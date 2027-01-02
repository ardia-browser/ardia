import assert from "node:assert/strict";
import { test } from "node:test";
import { matches, read } from "../../../scripts/lib/gpui-source.mjs";

const sparkleKeys = (plist) => matches(plist, /<key>(SU\w+)<\/key>/g);
const copiedKeys = (script) => script.match(/"\$feed_suffix" \\\n([\s\S]*?)<<'PY'/)?.[1].match(/\w+/g) ?? [];
const notCopied = (plist, script) => sparkleKeys(plist).filter((key) => !copiedKeys(script).includes(key));

test("the release app carries every Sparkle setting, and Sparkle checks an update's signature before unpacking it", () => {
  const script = `python3 -I - "$plist" "$feed_suffix" \\\n  SUFeedURL \\\n  SUPublicEDKey <<'PY' || die "SUExtra"\n`;
  assert.deepEqual(notCopied("<key>SUFeedURL</key><key>SUPublicEDKey</key><key>SUExtra</key><key>ACOther</key>", script), ["SUExtra"]);
  const plist = read("crates/app/resources/release/Info.plist");
  assert.match(plist, /<key>SUVerifyUpdateBeforeExtraction<\/key>\s*<true\/>/);
  assert.deepEqual(notCopied(plist, read("scripts/release/archive.sh")), [], "archive.sh drops a setting its key list doesn't name");
});
