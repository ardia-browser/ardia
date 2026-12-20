import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const reader = readFileSync(new URL("../crates/ardia-app/src/google_preview.js", import.meta.url), "utf8");
const calendar = "https://calendar.google.com/calendar/u/2/r/week";
const inbox = "https://mail.google.com/mail/u/1/#inbox";

async function preview(url, elements, options = {}) {
  const context = {
    Date: class extends Date {
      constructor(...args) {
        super(...(args.length ? args : [2026, 11, 19, 14, 15]));
      }
    },
    URL,
    AbortSignal,
    location: new URL(url),
    document: { querySelectorAll: () => elements, querySelector: selector => selector === "tr.zA" ? null : {} },
    ...options,
  };
  return structuredClone(await runInNewContext(reader, context)());
}

function chip(id, label, day, hidden = false) {
  return {
    getAttribute: name => name === "data-eventid" ? id : label,
    closest: selector => {
      if (selector.includes("hidden")) return hidden ? {} : null;
      if (selector === "[data-date]" && day) return { getAttribute: () => day };
    },
  };
}

test("Calendar filters ended events and sorts ongoing, all-day and upcoming events by day", async () => {
  const chips = [
    chip("a", "All day, Holiday", "2026-12-20"),
    chip("b", "10am to 11am, Yesterday", "2026-12-18"),
    chip("c", "14:00 to 14:15, Finished", "2026-12-19"),
    chip("d", "14:00 to 14:30, In progress, December 19, 2026"),
    chip("d", "14:00 to 14:30, Duplicate", "2026-12-19"),
    chip("e", "Saturday, December 19, 2026, 3:00pm to 3:30pm, Next up"),
    chip("f", "17:00 – 18:00, Hidden", "2026-12-19", true),
    chip("g", "Hele dagen, Bursdag", "2026-12-19"),
  ];
  const { rows } = await preview(calendar, chips);
  assert.deepEqual(rows.map(row => row.title), ["Bursdag", "In progress", "Next up", "Holiday"]);
  assert.equal(rows[1].url, "https://calendar.google.com/calendar/u/2/r/eventedit/d");
  assert.equal(rows[1].detail, "14:00 to 14:30");
  assert.deepEqual(rows.map(row => row.badge), ["Today", "Now", "Today", "Tomorrow"]);
});

test("Calendar reads the accessible description and packed day from a rendered chip", async () => {
  const node = chip("encoded_id", "");
  node.querySelector = () => ({ textContent: "11pm to 12am, Late call, Guest" });
  node.closest = selector => selector === "[data-datekey]" ? { getAttribute: () => 56 * 512 + 12 * 32 + 19 } : null;
  const { rows } = await preview(calendar, [node]);
  assert.equal(rows[0].detail, "11pm to 12am");
  assert.equal(rows[0].badge, "Today");
  assert.equal(rows[0].title, "Late call");
});

test("Calendar limits rows and never treats event IDs as arbitrary paths", async () => {
  const chips = Array.from({ length: 10 }, (_, i) => chip("../" + i, "All day, Plans", "2026-12-20"));
  const { rows } = await preview(calendar, chips);
  assert.equal(rows.length, 5);
  assert.ok(rows.every(row => row.url === ""));
});

test("Gmail uses the signed-in inbox and opens its matching thread", async () => {
  const email = {
    querySelector: selector => {
      if (selector === ".xW") return { textContent: "3:20 PM" };
      if (selector === ".bog") return { textContent: "Design  review" };
      return { getAttribute: name => name === "name" ? "Alex" : "a123" };
    },
  };
  const { rows } = await preview(inbox, [email]);
  assert.deepEqual(rows, [{ title: "Alex", detail: "Design review", badge: "3:20 PM", url: inbox + "/a123" }]);
});

test("Gmail reads the current account's unread feed when the tab shows another label", async () => {
  let request;
  const entry = {
    querySelector: name => ({
      title: { textContent: "Team lunch" },
      modified: { textContent: "2026-12-19T12:10:00" },
      "author name": { textContent: "Sam" },
      link: { getAttribute: () => "https://mail.google.com/mail?message_id=deadbeef" },
    })[name],
  };
  const { rows } = await preview(inbox.replace("inbox", "sent"), [], {
    fetch: async (url, options) => {
      request = { url, options };
      return { ok: true, text: async () => "<feed/>" };
    },
    DOMParser: class {
      parseFromString() {
        return { documentElement: { localName: "feed", querySelectorAll: () => [entry] } };
      }
    },
  });
  assert.equal(request.url, "https://mail.google.com/mail/u/1/feed/atom");
  assert.equal(request.options.mode, "same-origin");
  assert.equal(request.options.redirect, "error");
  const badge = new Date(2026, 11, 19, 12, 10).toLocaleTimeString(undefined, { timeStyle: "short" });
  assert.deepEqual(rows, [{ title: "Sam", detail: "Team lunch", badge, url: inbox + "/deadbeef" }]);
});

test("Failed feeds and unrelated origins don't report an empty inbox", async () => {
  const result = await preview(inbox, [], { fetch: async () => ({ ok: false }) });
  assert.equal(result.empty, "Open your inbox to see unread mail");
  assert.equal(await preview("https://mail.google.com.example.com/", []), null);
});

test("Calendar sorts abbreviated afternoon ranges by the implied starting period", async () => {
  const { rows } = await preview(calendar, [
    chip("f", "10 to 10:30pm, Late", "2026-12-20"),
    chip("c", "3 to 4pm, Later", "2026-12-20"),
    chip("d", "11:30 to 12pm, Lunch", "2026-12-20"),
    chip("e", "1pm to 2pm, Review", "2026-12-20"),
  ]);
  assert.deepEqual(rows.map(row => row.title), ["Lunch", "Review", "Later", "Late"]);
});

test("Calendar recognizes Norwegian labels and skips past local dates", async () => {
  const { rows } = await preview(calendar, [
    chip("c", "kl. 13.00 til 13.45, Ferdig, fredag 18. desember 2026"),
    chip("a", "kl. 16.00 til 17.00, Hente, lørdag 19. desember 2026"),
    chip("b", "18:00 – 19:00, Planlegge, Sunday, 20 December 2026"),
  ]);
  assert.deepEqual(rows.map(row => [row.title, row.badge]), [["Hente", "Today"], ["Planlegge", "Tomorrow"]]);
});

test("Calendar distinguishes no events from a page that has not loaded", async () => {
  assert.match((await preview(calendar, [])).empty, /No upcoming/);
  const result = await preview(calendar, [], { document: { querySelectorAll: () => [], querySelector: () => null } });
  assert.match(result.empty, /Open Google Calendar/);
});

test("Gmail does not fetch the default account when the pinned account is ambiguous", async () => {
  let fetched = false;
  const page = await preview("https://mail.google.com/mail/u/example@domain.com/#sent", [], {
    fetch: async () => { fetched = true; },
  });
  assert.equal(fetched, false);
  assert.equal(page.rows.length, 0);
});

test("A loaded inbox with only read conversations skips the feed", async () => {
  let fetched = false;
  const result = await preview(inbox, [], {
    document: { querySelectorAll: () => [], querySelector: () => ({}) },
    fetch: async () => { fetched = true; },
  });
  assert.equal(fetched, false);
  assert.equal(result.empty, "No unread mail");
  assert.equal(result.cacheEmpty, true);
});
