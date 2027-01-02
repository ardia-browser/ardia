import assert from "node:assert/strict";
import { test } from "node:test";

import { EMPTY_DRAFT, loginFromDraft } from "../src/editor.ts";
import { normalizePayload } from "../src/items.ts";
import type { Login } from "../src/items.ts";

const saved = (draft: Partial<typeof EMPTY_DRAFT>) => normalizePayload("login", loginFromDraft({ ...EMPTY_DRAFT, url: "https://github.com", ...draft }, null), 1) as Login;

test("spaces around a login's title and code setup aren't saved", () => {
  const login = saved({ title: " GitHub ", totp: " JBSWY3DPEHPK3PXP " });
  assert.equal(login.title, "GitHub");
  assert.equal(login.totp, "JBSWY3DPEHPK3PXP");
});

test("a field with only spaces counts as empty", () => {
  const login = saved({ title: "  ", totp: " " });
  assert.equal(login.title, "github.com");
  assert.equal(login.totp, undefined);
});

test("spaces in a username and a password are kept", () => {
  const login = saved({ username: " octo", password: " two words " });
  assert.equal(login.username, " octo");
  assert.equal(login.password, " two words ");
});
