import { afterEach, expect, test } from "bun:test";
import { cmdNetwork, handlePaused } from "../../src/browse/capture/network.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("network route answers with --status or --content-type when there is no --body", async () => {
  const { browser, ctx, state } = rig();
  const page = await state.page();
  await cmdNetwork(ctx, ["route", "**/api", "--status", "503"]);
  await cmdNetwork(ctx, ["route", "**/feed", "--content-type", "text/csv"]);
  await cmdNetwork(ctx, ["route", "**/plain"]);
  for (const name of ["api", "feed", "plain"]) await handlePaused(ctx, page, { requestId: name, resourceType: "Fetch", request: { url: `http://x/${name}` } });
  const answers = browser.sent.filter((entry) => entry.method.startsWith("Fetch.") && entry.method !== "Fetch.enable");
  expect(answers.map((entry) => [entry.method, entry.params["responseCode"], entry.params["body"]])).toEqual([
    ["Fetch.fulfillRequest", 503, ""],
    ["Fetch.fulfillRequest", 200, ""],
    ["Fetch.continueRequest", undefined, undefined],
  ]);
});
