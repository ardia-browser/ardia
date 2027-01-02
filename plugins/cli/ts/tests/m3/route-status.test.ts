import { afterEach, expect, test } from "bun:test";
import { cmdNetwork, handlePaused } from "../../src/browse/capture/network.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { CdpError, Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import type { Sent } from "./core-helpers.ts";

afterEach(cleanup);

function fetchAnswers(sent: readonly Sent[]): Sent[] {
  return sent.filter((entry) => entry.method.startsWith("Fetch.") && entry.method !== "Fetch.enable");
}

test("network route fulfills --status and --content-type without --body", async () => {
  const { browser, ctx, state } = rig();
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/api", "--status", "503"]);
  await cmdNetwork(ctx, ["route", "**/feed", "--content-type", "text/csv"]);
  await cmdNetwork(ctx, ["route", "**/empty", "--status", "204", "--content-type", "application/json"]);
  await handlePaused(ctx, page, { requestId: "R1", resourceType: "Fetch", request: { url: "http://x/api" } });
  await handlePaused(ctx, page, { requestId: "R2", resourceType: "Fetch", request: { url: "http://x/feed" } });
  await handlePaused(ctx, page, { requestId: "R3", resourceType: "Fetch", request: { url: "http://x/empty" } });
  expect(fetchAnswers(browser.sent)).toEqual([
    {
      method: "Fetch.fulfillRequest",
      session: page.sessionId,
      params: {
        requestId: "R1",
        responseCode: 503,
        responsePhrase: "Service Unavailable",
        responseHeaders: [
          { name: "Content-Type", value: "text/plain" },
          { name: "Access-Control-Allow-Origin", value: "*" },
        ],
        body: "",
      },
    },
    {
      method: "Fetch.fulfillRequest",
      session: page.sessionId,
      params: {
        requestId: "R2",
        responseCode: 200,
        responseHeaders: [
          { name: "Content-Type", value: "text/csv" },
          { name: "Access-Control-Allow-Origin", value: "*" },
        ],
        body: "",
      },
    },
    {
      method: "Fetch.fulfillRequest",
      session: page.sessionId,
      params: {
        requestId: "R3",
        responseCode: 204,
        responsePhrase: "No Content",
        responseHeaders: [
          { name: "Content-Type", value: "application/json" },
          { name: "Access-Control-Allow-Origin", value: "*" },
        ],
        body: "",
      },
    },
  ]);
});

test("network route accepts boundary and unlisted HTTP status codes with responsePhrase", async () => {
  const { browser, ctx, state } = rig();
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/low", "--status", "100"]);
  await cmdNetwork(ctx, ["route", "**/unlisted-299", "--status", "299"]);
  await cmdNetwork(ctx, ["route", "**/unlisted-520", "--status", "520"]);
  await cmdNetwork(ctx, ["route", "**/high", "--status", "599"]);
  await handlePaused(ctx, page, { requestId: "R1", resourceType: "Fetch", request: { url: "http://x/low" } });
  await handlePaused(ctx, page, { requestId: "R2", resourceType: "Fetch", request: { url: "http://x/unlisted-299" } });
  await handlePaused(ctx, page, { requestId: "R3", resourceType: "Fetch", request: { url: "http://x/unlisted-520" } });
  await handlePaused(ctx, page, { requestId: "R4", resourceType: "Fetch", request: { url: "http://x/high" } });
  expect(
    fetchAnswers(browser.sent).map((entry) => [
      entry.method,
      entry.params["responseCode"],
      entry.params["responsePhrase"],
      entry.params["body"],
    ]),
  ).toEqual([
    ["Fetch.fulfillRequest", 100, "Continue", ""],
    ["Fetch.fulfillRequest", 299, "Status", ""],
    ["Fetch.fulfillRequest", 520, "Status", ""],
    ["Fetch.fulfillRequest", 599, "Status", ""],
  ]);
});

test("network route keeps plain and filter-only routes continuing", async () => {
  const { browser, ctx, state } = rig();
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/plain"]);
  await cmdNetwork(ctx, ["route", "**/filtered", "--resource-type", "fetch"]);
  await cmdNetwork(ctx, ["route", "**/override", "--status", "503"]);
  await cmdNetwork(ctx, ["route", "**/override"]);
  await handlePaused(ctx, page, { requestId: "R1", resourceType: "Fetch", request: { url: "http://x/plain" } });
  await handlePaused(ctx, page, { requestId: "R2", resourceType: "Fetch", request: { url: "http://x/filtered" } });
  await handlePaused(ctx, page, { requestId: "R3", resourceType: "Fetch", request: { url: "http://x/override" } });
  expect(fetchAnswers(browser.sent)).toEqual([
    { method: "Fetch.continueRequest", session: page.sessionId, params: { requestId: "R1" } },
    { method: "Fetch.continueRequest", session: page.sessionId, params: { requestId: "R2" } },
    { method: "Fetch.continueRequest", session: page.sessionId, params: { requestId: "R3" } },
  ]);
});

test("network route keeps --abort and explicit --body unchanged", async () => {
  const { browser, ctx, state } = rig();
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/blocked", "--abort"]);
  await cmdNetwork(ctx, ["route", "**/blocked-status", "--abort", "--status", "503"]);
  await cmdNetwork(ctx, ["route", "**/json", "--body", '{"ok":true}', "--status", "201"]);
  await cmdNetwork(ctx, ["route", "**/blank", "--body", ""]);
  await handlePaused(ctx, page, { requestId: "R1", resourceType: "Fetch", request: { url: "http://x/blocked" } });
  await handlePaused(ctx, page, { requestId: "R2", resourceType: "Fetch", request: { url: "http://x/blocked-status" } });
  await handlePaused(ctx, page, { requestId: "R3", resourceType: "Fetch", request: { url: "http://x/json" } });
  await handlePaused(ctx, page, { requestId: "R4", resourceType: "Fetch", request: { url: "http://x/blank" } });
  expect(fetchAnswers(browser.sent)).toEqual([
    { method: "Fetch.failRequest", session: page.sessionId, params: { requestId: "R1", errorReason: "BlockedByClient" } },
    { method: "Fetch.failRequest", session: page.sessionId, params: { requestId: "R2", errorReason: "BlockedByClient" } },
    {
      method: "Fetch.fulfillRequest",
      session: page.sessionId,
      params: {
        requestId: "R3",
        responseCode: 201,
        responsePhrase: "Created",
        responseHeaders: [
          { name: "Content-Type", value: "application/json" },
          { name: "Access-Control-Allow-Origin", value: "*" },
        ],
        body: Buffer.from('{"ok":true}', "utf8").toString("base64"),
      },
    },
    {
      method: "Fetch.fulfillRequest",
      session: page.sessionId,
      params: {
        requestId: "R4",
        responseCode: 200,
        responseHeaders: [
          { name: "Content-Type", value: "text/plain" },
          { name: "Access-Control-Allow-Origin", value: "*" },
        ],
        body: "",
      },
    },
  ]);
});

test("network route rejects an empty --status before enabling interception", async () => {
  const { browser, ctx, state } = rig();
  await expect(cmdNetwork(ctx, ["route", "**/api", "--status", ""])).rejects.toMatchObject({
    name: "ValueError",
    message: "invalid literal for int() with base 10: ''",
  });
  expect(browser.methods()).not.toContain("Fetch.enable");
  expect(captureOf(state).routes).toEqual([]);
});

test("network route rejects out-of-range --status before enabling interception", async () => {
  for (const status of ["0", "99", "600"]) {
    const { browser, ctx, state } = rig();
    let caught: unknown;
    try {
      await cmdNetwork(ctx, ["route", "**/api", "--status", status]);
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Usage);
    expect((caught as Usage).message).toBe("--status takes an HTTP status code from 100 to 599");
    expect(browser.methods()).not.toContain("Fetch.enable");
    expect(captureOf(state).routes).toEqual([]);
  }
});

test("handlePaused fails the request when Fetch.fulfillRequest throws BrowseError", async () => {
  const { browser, ctx, state } = rig((method) => {
    if (method === "Fetch.fulfillRequest") return new CdpError("Fetch.fulfillRequest", "Invalid responseCode");
    return undefined;
  });
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/api", "--status", "503"]);
  await handlePaused(ctx, page, { requestId: "R1", resourceType: "Fetch", request: { url: "http://x/api" } });
  expect(fetchAnswers(browser.sent).map((entry) => [entry.method, entry.params])).toEqual([
    ["Fetch.fulfillRequest", {
      requestId: "R1",
      responseCode: 503,
      responsePhrase: "Service Unavailable",
      responseHeaders: [
        { name: "Content-Type", value: "text/plain" },
        { name: "Access-Control-Allow-Origin", value: "*" },
      ],
      body: "",
    }],
    ["Fetch.failRequest", { requestId: "R1", errorReason: "Failed" }],
  ]);

  const failing = rig((method) => {
    if (method === "Fetch.fulfillRequest") return new CdpError("Fetch.fulfillRequest", "Invalid responseCode");
    if (method === "Fetch.failRequest") return new CdpError("Fetch.failRequest", "Request no longer paused");
    return undefined;
  });
  const failingPage = await failing.state.page();
  await cmdNetwork(failing.ctx, ["route", "**/api", "--status", "503"]);
  await expect(handlePaused(failing.ctx, failingPage, { requestId: "R2", resourceType: "Fetch", request: { url: "http://x/api" } })).resolves.toBeUndefined();
  expect(fetchAnswers(failing.browser.sent).map((entry) => entry.method)).toEqual(["Fetch.fulfillRequest", "Fetch.failRequest"]);
});
