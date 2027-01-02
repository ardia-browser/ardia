import { expect, test } from "bun:test";
import { parseWhen } from "../../src/app-manifest/pluginWhen.ts";

const problem = (source: string) => {
  const read = parseWhen(source);
  return read.ok ? null : read.problem;
};

test("a when condition with no && or || between its parts names the part that is out of place", () => {
  expect(problem("isPinned isSplit")).toBe('has "isSplit" out of place');
  expect(problem('urlHost == "example.com" isPinned')).toBe('has "isPinned" out of place');
  expect(problem("isPinned)")).toBe('has ")" out of place');
  expect(problem("tabCount 3")).toBe("has 3 out of place");
  expect(problem('isPinned ""')).toBe('has "" out of place');
  expect(problem("isPinned && isSplit")).toBe(null);
});

test("a leftover part inside parentheses is named, and only a missing ) is reported as missing", () => {
  expect(problem("(isPinned isSplit)")).toBe('has "isSplit" out of place');
  expect(problem("!(isPinned (isSplit))")).toBe('has "(" out of place');
  expect(problem('(tabCount == 3 "")')).toBe('has "" out of place');
  expect(problem("(isPinned")).toBe("has a ( without its )");
  expect(problem("((isPinned)")).toBe("has a ( without its )");
  expect(problem("(isPinned && isSplit)")).toBe(null);
});
