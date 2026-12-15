import { test } from "node:test";
import assert from "node:assert/strict";
import { viewerFor } from "./admin-gate.ts";

test("signed out", () => assert.deepEqual(viewerFor(null), { state: "signed-out" }));
test("allowed with owner role", () =>
  assert.deepEqual(viewerFor({ email: "Owner@Example.com", emailVerified: true, role: "owner", isAnonymous: false, banned: false }), {
    state: "allowed",
    email: "owner@example.com",
    role: "owner",
  }));
test("allowed with admin role", () =>
  assert.deepEqual(viewerFor({ email: "admin@example.com", emailVerified: true, role: "admin" }), {
    state: "allowed",
    email: "admin@example.com",
    role: "admin",
  }));
test("denied for member role", () =>
  assert.deepEqual(viewerFor({ email: "dev@example.com", role: "member" }), {
    state: "denied",
    email: "dev@example.com",
  }));
test("denied for anonymous user even with admin role", () =>
  assert.equal(viewerFor({ email: "anon@anon.ardia.dev", role: "admin", isAnonymous: true }).state, "denied"));
test("denied for banned admin", () =>
  assert.equal(viewerFor({ email: "admin@example.com", role: "admin", banned: true }).state, "denied"));
test("denied with non-string or unknown role", () => {
  for (const role of [null, undefined, "", "superuser", true, 1, ["admin"]]) {
    assert.equal(viewerFor({ email: "owner@example.com", role }).state, "denied");
  }
});
test("denied for unverified email even with owner role", () => {
  assert.equal(viewerFor({ email: "owner@example.com", role: "owner" }).state, "denied");
  assert.equal(viewerFor({ email: "owner@example.com", emailVerified: false, role: "owner" }).state, "denied");
});
test("denied with no email", () =>
  assert.equal(viewerFor({ email: null, role: "owner" }).state, "denied"));
