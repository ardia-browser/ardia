import assert from "node:assert/strict";
import { test } from "node:test";

import { EMPTY_DRAFT, loginFromDraft } from "../src/editor.ts";
import type { Draft } from "../src/editor.ts";
import { normalizePayload } from "../src/items.ts";
import type { Login } from "../src/items.ts";

function saved(draft: Partial<Draft>, existing: Login | null = null): Login {
  return normalizePayload("login", loginFromDraft({ ...EMPTY_DRAFT, url: "https://github.com", ...draft }, existing), 1) as Login;
}

test("spaces around a login's title, address and code setup aren't saved", () => {
  const login = saved({ title: " GitHub ", url: " https://github.com ", totp: " JBSWY3DPEHPK3PXP\n" });
  assert.equal(login.title, "GitHub");
  assert.deepEqual(login.urls, ["https://github.com"]);
  assert.equal(login.totp, "JBSWY3DPEHPK3PXP");
});

test("a field with only spaces counts as empty", () => {
  const login = saved({ title: "  ", totp: " " });
  assert.equal(login.title, "github.com");
  assert.equal(login.totp, undefined);
  assert.equal(saved({ title: " ", url: " " }).title, "Login");
});

test("replacing a saved code setup with spaces removes it", () => {
  const existing: Login = { title: "GitHub", username: "octo", password: "pw", urls: ["https://github.com"], totp: "JBSWY3DPEHPK3PXP", updatedAt: 1 };
  assert.equal(saved({ title: "GitHub", totp: " " }, existing).totp, undefined);
});

test("spaces in a username and a password are kept", () => {
  const login = saved({ username: " octo", password: " two words " });
  assert.equal(login.username, " octo");
  assert.equal(login.password, " two words ");
});
