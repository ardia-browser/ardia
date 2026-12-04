import assert from "node:assert/strict";
import test from "node:test";
import { ComponentType } from "discord.js";
import { COMMANDS, PUBLIC_COMMANDS, STAFF_COMMANDS, commandCard } from "./commands.js";
import { loadCommunityConfig } from "./config.js";
import { findSimilar, keywords, missingBugDetails, parsePostId, rankPosts } from "./forum.js";
import { guessPlatformTag, reportBody, reportModal, reportTitle } from "./report.js";
import { issueBody, issueLabels, newIssueUrl } from "./triage.js";

const config = loadCommunityConfig({});
const platformTags = config.platformTags;

test("keywords drop stop words and fold synonyms", () => {
  assert.deepEqual(
    [...keywords("Auto Picture-in-Picture doesn't trigger anymore")].sort(),
    ["automat", "pip", "trigger"],
  );
  assert.ok(keywords("Copy URL shortcut").has("link"));
});

test("findSimilar matches the same bug worded differently", () => {
  const similar = findSimilar("PiP no longer opens automatically when I change tab", [
    { id: "1", title: "Auto Picture-in-Picture doesn't trigger anymore" },
    { id: "2", title: "Address bar hidden when placed in the toolbar" },
    { id: "3", title: "Logged out of Google every time I restart" },
  ]);
  assert.deepEqual(similar.map((post) => post.id), ["1"]);
});

test("findSimilar matches the same idea worded differently", () => {
  const similar = findSimilar("Add a 'copy URL' shortcut next to the URL", [
    { id: "1", title: "Copy link button in the address bar" },
    { id: "2", title: "Unlock saved passwords with Touch ID" },
    { id: "3", title: "Sync tabs between devices" },
  ]);
  assert.deepEqual(similar.map((post) => post.id), ["1"]);
});

test("findSimilar stays quiet for unrelated posts", () => {
  assert.deepEqual(
    findSimilar("Unlock saved passwords with Touch ID", [
      { id: "1", title: "Sync tabs between devices" },
      { id: "2", title: "Copy link button in the address bar" },
    ]),
    [],
  );
});

test("missingBugDetails asks for platform, version and steps", () => {
  assert.deepEqual(
    missingBugDetails({ tagNames: ["Nightly"], content: "it crashes all the time when I refresh, please fix", platformTags }),
    ["platform", "steps"],
  );
  assert.deepEqual(missingBugDetails({ tagNames: [], content: "broken", platformTags }), ["platform", "version", "steps"]);
});

test("missingBugDetails is satisfied by a complete report", () => {
  const content = "Version: 0.2.50 (stable), macOS 15.2\nSteps: play a video, switch tab\nExpected: PiP\nActual: nothing";
  assert.deepEqual(missingBugDetails({ tagNames: ["macOS"], content, platformTags }), []);
});

test("every public command has a card with a container", () => {
  for (const command of PUBLIC_COMMANDS) {
    const components = commandCard(command.name);
    assert.ok(components, command.name);
    assert.equal((components[0] as { type: number }).type, ComponentType.Container);
  }
  assert.equal(commandCard("unknown"), undefined);
});

test("commands include staff tools and the Report as bug menu", () => {
  const names = COMMANDS.map((command) => command.name);
  assert.ok(names.includes("duplicate") && names.includes("issue") && names.includes("Report as bug"));
  for (const command of STAFF_COMMANDS) assert.ok(command.default_member_permissions, command.name);
});

function cardText(components: unknown): string {
  return JSON.stringify(components);
}

test("help lists every public command and hides staff tools from members", () => {
  const member = cardText(commandCard("help", false));
  for (const command of PUBLIC_COMMANDS) assert.ok(member.includes(`/${command.name}`), command.name);
  assert.ok(member.includes("Report as bug"));
  assert.ok(!member.includes("/duplicate"));
  assert.ok(cardText(commandCard("help", true)).includes("/duplicate"));
});

test("guessPlatformTag uses the channel first, then a single platform role", () => {
  assert.equal(guessPlatformTag({ channelName: "windows", roleNames: ["macOS"], platformTags }), "Windows");
  assert.equal(guessPlatformTag({ channelName: "general", roleNames: ["macOS", "Nightly tester"], platformTags }), "macOS");
  assert.equal(guessPlatformTag({ channelName: "general", roleNames: ["macOS", "iOS"], platformTags }), undefined);
});

test("reportTitle takes the first line without mentions and stays short", () => {
  assert.equal(reportTitle("<@123> copy link button disappears\nmore details"), "copy link button disappears");
  assert.ok(reportTitle("x".repeat(200)).length <= 90);
});

test("reportBody credits the author and links the original message", () => {
  const body = reportBody({ details: "It breaks", authorId: "1", reporterId: "2", messageUrl: "https://discord.com/channels/9/8/7" });
  assert.match(body, /<@1>, moved here by <@2>/);
  assert.match(body, /\(https:\/\/discord.com\/channels\/9\/8\/7\)/);
});

test("issue helpers map platform tags to GitHub labels and fit in a link button", () => {
  assert.deepEqual(issueLabels(["Windows", "Nightly", "macOS"]), ["bug", "windows"]);
  assert.match(issueBody("Steps", "https://discord.com/channels/1/2"), /Reported on Discord: https:\/\/discord.com\/channels\/1\/2/);
  const url = newIssueUrl("A very long title ".repeat(10), "https://discord.com/channels/1577397249443627079/1577459336391696434", ["bug", "windows"]);
  assert.ok(url.length <= 512, String(url.length));
});

test("report modal fits Discord limits", () => {
  const modal = reportModal({ channelId: "1", id: "2", content: "x".repeat(5_000) });
  assert.ok(modal.title.length <= 45);
  for (const row of modal.components) {
    for (const input of row.components) {
      assert.ok(input.label.length <= 45, input.label);
      assert.ok((input.value ?? "").length <= input.max_length, input.custom_id);
    }
  }
});

test("parsePostId accepts a link, a mention or a raw id", () => {
  assert.equal(parsePostId("https://discord.com/channels/1577397249443627079/1577459336391696434"), "1577459336391696434");
  assert.equal(parsePostId("<#1577459336391696434>"), "1577459336391696434");
  assert.equal(parsePostId("1577459336391696434"), "1577459336391696434");
  assert.equal(parsePostId("copy link"), undefined);
});

test("rankPosts finds posts from a few typed words", () => {
  const posts = [
    { id: "1", title: "Auto Picture-in-Picture doesn't trigger anymore" },
    { id: "2", title: "Copy link button" },
    { id: "3", title: "Windows: address bar missing" },
  ];
  assert.deepEqual(rankPosts("copy", posts).map((post) => post.id), ["2"]);
  assert.deepEqual(rankPosts("pip", posts).map((post) => post.id), ["1"]);
  assert.equal(rankPosts("", posts).length, 3);
});

test("generic failure words alone don't make a duplicate", () => {
  assert.deepEqual(
    findSimilar("Auto PiP stopped working again", [{ id: "1", title: "Phone: a page stays on This Webpage Stopped Working instead of reloading" }]),
    [],
  );
});

test("triage card: nothing to say, missing details, matches with buttons", async () => {
  const { triageCard, parseConfirmation } = await import("./confirm.js");
  assert.equal(triageCard({ kind: "bug", missing: [], posts: [], issues: [] }), undefined);
  const missingOnly = JSON.stringify(triageCard({ kind: "bug", missing: ["platform", "steps"], posts: [], issues: [] }));
  assert.match(missingOnly, /Help us fix it faster/);
  assert.doesNotMatch(missingOnly, /custom_id/);

  const card = triageCard({
    kind: "bug",
    missing: [],
    posts: [{ id: "1577459336391696434", title: "Auto PiP broken" }, { id: "1577461803477377077", title: "PiP no longer opens" }],
    issues: [{ number: 6080, title: "A very long GitHub issue title ".repeat(5), url: "https://github.com/ardia-browser/ardia/issues/6080", closed: true }],
  });
  const raw = JSON.stringify(card);
  assert.match(raw, /Seen this before/);
  const ids = [...raw.matchAll(/"custom_id":"([^"]+)"/g)].map((match) => match[1] as string);
  assert.equal(ids.length, 5);
  for (const id of ids) {
    assert.ok(id.length <= 100, id);
    assert.ok(parseConfirmation(id), id);
  }
  assert.deepEqual(parseConfirmation(ids[3] as string), { kind: "all", ids: ["1577459336391696434", "1577461803477377077"], issue: 6080 });
  for (const label of raw.matchAll(/"label":"([^"]+)"/g)) assert.ok((label[1] ?? "").length <= 80);
});

test("parseConfirmation rejects malformed ids", async () => {
  const { parseConfirmation } = await import("./confirm.js");
  assert.deepEqual(parseConfirmation("dup:no"), { kind: "no" });
  assert.equal(parseConfirmation("dup:post:abc"), undefined);
  assert.equal(parseConfirmation("dup:all:abc"), undefined);
  assert.equal(parseConfirmation("report-bug:1:2"), undefined);
});

test("resolvedCard keeps the text, drops the buttons and adds the result", async () => {
  const { triageCard, resolvedCard } = await import("./confirm.js");
  const card = triageCard({ kind: "idea", missing: [], posts: [{ id: "1577459336391696434", title: "Copy link" }], issues: [] }) ?? [];
  const resolved = JSON.stringify(resolvedCard(card as unknown[], "♻️ Merged"));
  assert.doesNotMatch(resolved, /custom_id/);
  assert.match(resolved, /<#1577459336391696434>/);
  assert.match(resolved, /♻️ Merged/);
});

test("browser-generic words alone don't make a duplicate", () => {
  assert.deepEqual(
    findSimilar("Auto PiP doesnt open on tab change", [{ id: "1", title: "The Auto-Hide Tabs shortcut is hard to find" }]),
    [],
  );
});

test("updateMissingBlock refreshes the checklist and only when it changes", async () => {
  const { triageCard, updateMissingBlock } = await import("./confirm.js");
  const card = triageCard({ kind: "bug", missing: ["platform", "version", "steps"], posts: [{ id: "1577459336391696434", title: "x" }], issues: [] }) ?? [];
  const fewer = updateMissingBlock(card as unknown[], ["steps"]);
  assert.ok(fewer);
  const fewerText = JSON.stringify(fewer);
  assert.match(fewerText, /Steps/);
  assert.doesNotMatch(fewerText, /Platform/);
  assert.match(fewerText, /custom_id/);
  const done = JSON.stringify(updateMissingBlock(fewer as unknown[], []));
  assert.match(done, /All set, thanks/);
  assert.equal(updateMissingBlock(JSON.parse(done), []), undefined);
  const duplicatesOnly = triageCard({ kind: "bug", missing: [], posts: [{ id: "1577459336391696434", title: "x" }], issues: [] }) ?? [];
  assert.equal(updateMissingBlock(duplicatesOnly as unknown[], ["platform"]), undefined);
});

test("All platforms counts as a platform, and the platform ask can be turned off", () => {
  const content = "Version 0.2.50. Steps: open a page, close the lid, open it again. Expected: page. Actual: blank tab.";
  assert.deepEqual(missingBugDetails({ tagNames: ["All platforms"], content, platformTags }), []);
  assert.deepEqual(missingBugDetails({ tagNames: [], content, platformTags, askPlatform: false }), []);
  assert.equal(loadCommunityConfig({}).ideasForum, "features");
  assert.equal(loadCommunityConfig({ COMMUNITY_ASK_PLATFORM: "false" }).askPlatform, false);
});
