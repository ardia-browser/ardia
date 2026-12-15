import assert from "node:assert/strict";
import { test } from "node:test";
import { lookupSessionUser } from "./session-lookup.ts";

function recorder(response: Response) {
  const calls: { url: string; headers: Record<string, string> }[] = [];
  const fetcher = (async (url: string, init?: RequestInit) => {
    calls.push({ url, headers: (init?.headers ?? {}) as Record<string, string> });
    return response.clone();
  }) as unknown as typeof fetch;
  return { calls, fetcher };
}

const signedIn = new Request("https://dash.ardia.dev/", {
  headers: { cookie: "__Secure-better-auth.session_token=abc", "fly-client-ip": "203.0.113.9" },
});

test("no cookie or bearer means signed out without a lookup", async () => {
  const { calls, fetcher } = recorder(new Response("{}"));
  assert.equal(await lookupSessionUser(new Request("https://dash.ardia.dev/"), "http://auth:3000", fetcher), null);
  assert.equal(calls.length, 0);
});

test("forwards the session cookie and the client address to get-session", async () => {
  const user = { id: "u1", email: "owner@example.com", emailVerified: true, role: "owner" };
  const { calls, fetcher } = recorder(Response.json({ user }));
  assert.deepEqual(await lookupSessionUser(signedIn, "http://auth:3000", fetcher), user);
  assert.equal(calls[0]?.url, "http://auth:3000/api/auth/get-session");
  assert.equal(calls[0]?.headers.cookie, "__Secure-better-auth.session_token=abc");
  assert.equal(calls[0]?.headers["x-forwarded-for"], "203.0.113.9");
});

test("a 401 or an empty session is signed out", async () => {
  assert.equal(await lookupSessionUser(signedIn, "http://auth:3000", recorder(new Response(null, { status: 401 })).fetcher), null);
  assert.equal(await lookupSessionUser(signedIn, "http://auth:3000", recorder(Response.json(null)).fetcher), null);
});

test("rate limits and outages surface as errors instead of signing the admin out", async () => {
  for (const status of [429, 500, 503]) {
    await assert.rejects(
      lookupSessionUser(signedIn, "http://auth:3000", recorder(new Response("busy", { status })).fetcher),
      new RegExp(`Session lookup failed \\(${status}\\)`),
    );
  }
});
