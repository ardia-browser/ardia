import { expect, test } from "bun:test";
import { extractHtml } from "../../src/browse/read/readurl.ts";

const SINGLE = ["address", "aside", "caption", "dialog", "figcaption", "footer", "hgroup", "menu", "nav", "search"];
const NESTED = [["details", "summary"], ["fieldset", "legend"], ["figure", "figcaption"]];

test("a page's text breaks the line where a browser does", () => {
  for (const tag of SINGLE) expect(extractHtml(`before<${tag}>inside</${tag}>after`, true, true).content).toBe("before\ninside\nafter");
  for (const [outer, inner] of NESTED) {
    expect(extractHtml(`before<${outer}><${inner}>head</${inner}>body</${outer}>after`, true, true).content).toBe("before\nhead\nbody\nafter");
  }
  expect(extractHtml("before<b>inside</b><button>after</button>", true, true).content).toBe("beforeinsideafter");
});
