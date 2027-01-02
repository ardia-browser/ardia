import type { Option, Parsed, Spec } from "./argv.ts";
import { call as callControl } from "./control.ts";
import { recordedSocketCode } from "./error-codes.ts";
import { HookValueError, parseDurationExact } from "./hooks/model.ts";
import { type JsonObject, object, type Value } from "./json.ts";
import { shown } from "./printable.ts";
import { pretty } from "./render.ts";
import { type Context, failureOf, noteUnreachable } from "./runner.ts";
import { strOf } from "./util/repr.ts";
import { untrustedText, wrapUntrusted } from "./browse/untrusted.ts";

const MOST_RESULTS = 100n;
const MOST_DAYS = 3650n;
const WHOLE = /^[0-9]{1,9}$/;
const SCOPED = /^(?:site|url):/iu;
const SITE = /^[^\s/?#@]+$/u;
const ADDRESS = /^https?:\/\/[^\s/?#]+\S*$/iu;

const DATA_DIR: Option = { names: ["--data-dir"], dest: "data_dir", kind: "value" };
const JSON_FLAG: Option = { names: ["--json"], dest: "json", kind: "flag" };
const PROFILE: Option = { names: ["--profile"], dest: "profile", kind: "value" };
const COMMON = [DATA_DIR, JSON_FLAG];
const RULES: Spec = { positionals: [{ dest: "rules", nargs: "some" }], options: [...COMMON, { names: ["--regex"], dest: "regex", kind: "flag" }] };

function whole(text: string, least: bigint, most: bigint): boolean {
  return WHOLE.test(text) && BigInt(text) >= least && BigInt(text) <= most;
}

export const PAGE_VERBS = ["search", "status", "block", "allow", "unlist", "keep", "delete"];

export const PAGE_SPECS: Record<string, Spec> = {
  search: {
    positionals: [{ dest: "words", nargs: "some" }],
    options: [
      ...COMMON,
      PROFILE,
      { names: ["--site"], dest: "site", kind: "value", group: "where" },
      { names: ["--url"], dest: "url", kind: "value", group: "where" },
      { names: ["--limit"], dest: "limit", kind: "value" },
    ],
  },
  status: { positionals: [], options: COMMON },
  block: RULES,
  allow: RULES,
  unlist: RULES,
  keep: { positionals: [{ dest: "days", nargs: "one" }], options: COMMON },
  delete: {
    positionals: [],
    options: [
      ...COMMON,
      PROFILE,
      { names: ["--all"], dest: "all", kind: "flag", group: "what" },
      { names: ["--site"], dest: "site", kind: "value", group: "what" },
      { names: ["--since"], dest: "since", kind: "value", group: "what" },
    ],
  },
};

class Refused extends Error {}

type Ask = { method: string; params: JsonObject };

function withProfile(parsed: Parsed, params: JsonObject): JsonObject {
  const profile = parsed.values.get("profile");
  if (profile !== undefined) params.set("profile", profile);
  return params;
}

function sinceMillis(text: string): bigint {
  let seconds: bigint | null;
  try {
    seconds = parseDurationExact(text);
  } catch (error) {
    if (error instanceof HookValueError) throw new Refused(error.message);
    throw error;
  }
  if (seconds === null || seconds <= 0n) throw new Refused(`--since ${text}: give a time like 30m, 12h or 7d`);
  const since = BigInt(Date.now()) - seconds * 1000n;
  return since > 0n ? since : 0n;
}

function searchAsk(parsed: Parsed): Ask {
  const words = parsed.lists.get("words") ?? [];
  const site = parsed.values.get("site");
  const url = parsed.values.get("url");
  const limit = parsed.values.get("limit");
  if (limit !== undefined && !whole(limit, 1n, MOST_RESULTS)) throw new Refused(`--limit ${limit}: give a number from 1 to ${MOST_RESULTS}`);
  if (site !== undefined && !SITE.test(site)) throw new Refused(`--site ${site}: give a site like example.com`);
  if (url !== undefined && !(ADDRESS.test(url) && URL.canParse(url))) throw new Refused(`--url ${url}: give a whole address like https://example.com/page`);
  const second = site !== undefined || url !== undefined ? words.join(" ").split(/\s+/u).find((word) => SCOPED.test(word)) : undefined;
  if (second !== undefined) throw new Refused(`${second}: give one place to search, not two`);
  const scope = site !== undefined ? [`site:${site}`] : url !== undefined ? [`url:${url}`] : [];
  const params = withProfile(parsed, object([["query", [...scope, ...words].join(" ")]]));
  if (limit !== undefined) params.set("limit", BigInt(limit));
  return { method: "history.text.search", params };
}

function keepAsk(parsed: Parsed): Ask {
  const days = parsed.values.get("days") as string;
  if (days !== "forever" && !whole(days, 1n, MOST_DAYS)) throw new Refused(`keep ${days}: give a number of days from 1 to ${MOST_DAYS}, or forever`);
  return { method: "history.text.keep", params: object([["days", days === "forever" ? 0n : BigInt(days)]]) };
}

function deleteAsk(parsed: Parsed): Ask {
  const params = withProfile(parsed, object([]));
  const site = parsed.values.get("site");
  const since = parsed.values.get("since");
  if (parsed.flags.has("all")) params.set("all", true);
  else if (site !== undefined) params.set("site", site);
  else if (since !== undefined) params.set("since", sinceMillis(since));
  else throw new Refused("delete: say what to delete with --all, --site or --since");
  return { method: "history.text.delete", params };
}

function rulesOf(parsed: Parsed): string[] {
  const rules = parsed.lists.get("rules") ?? [];
  return parsed.flags.has("regex") ? rules.map((rule) => (rule.startsWith("regex:") ? rule : `regex:${rule}`)) : rules;
}

function size(bytes: number): string {
  const units = ["bytes", "KB", "MB", "GB"];
  let at = 0;
  let left = bytes;
  while (left >= 1000 && at < units.length - 1) {
    left /= 1000;
    at += 1;
  }
  return `${at === 0 ? left : left.toFixed(1)} ${units[at]}`;
}

const text = (value: Value | undefined): string => (value === undefined || value === null ? "" : shown(strOf(value)));
const fields = (value: Value | undefined): JsonObject => (value instanceof Map ? value : new Map());
const items = (value: Value | undefined): Value[] => (Array.isArray(value) ? value : []);

function describeHit(hit: JsonObject): string[] {
  const source = hit.get("sourceUrl");
  const lines = [text(hit.get("title")) || text(hit.get("url")), `  ${text(hit.get("url"))}`];
  if (typeof source === "string" && source !== hit.get("url")) lines.push(`  seen on ${text(source)}`);
  const snippet = text(hit.get("snippet"));
  if (snippet !== "") lines.push(`  ${snippet}`);
  return lines;
}

function describeRules(reply: JsonObject): string[] {
  return ["block", "allow"].flatMap((list) => items(reply.get(list)).map((rule) => `${list}  ${text(rule)}`));
}

const STATES: Record<string, string> = {
  off: "Page text search is off. A person can turn it on in Settings › General › Privacy › Search the text of pages.",
  locked: "Page text search is on, but Ardia can't read its key. Unlock this device's keychain, then try again.",
  unavailable: "Page text search is on, but what it stored isn't available right now. Try again in a minute.",
};

function describeStatus(reply: JsonObject): string[] {
  const days = reply.get("keepDays");
  const pages = reply.get("pages");
  const first = STATES[strOf(reply.get("state") ?? null)] ?? `${text(pages)} page${pages === 1n ? "" : "s"}, ${size(Number(reply.get("bytes") ?? 0n))}`;
  return [first, days === 0n ? "kept forever" : `kept for ${text(days)} day${days === 1n ? "" : "s"}`, ...describeRules(reply)];
}

const ADDRESSES = ["url", "sourceUrl"];
const escaped = (text: string, which: RegExp): string => text.replace(which, (char) => `%${char.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}`);

export function safeAddress(url: string): string {
  const [, origin, rest] = /^([a-z]+:\/\/[^/?#]*)(.*)$/isu.exec(url) ?? [undefined, "", url];
  const tries = [url, origin + escaped(rest as string, /[_|[\]{}<>]/gu), origin + escaped(rest as string, /(?<!%[0-9A-F]?)[A-Za-z_|[\]{}<>-]/giu)];
  return tries.find((text) => untrustedText(text) === text) ?? (origin as string);
}

function neutralized(key: string, value: Value): Value {
  if (typeof value === "string") return ADDRESSES.includes(key) ? safeAddress(value) : untrustedText(value);
  return Array.isArray(value) ? value.map((item) => neutralized(key, item)) : value;
}

export function safeResults(result: Value): JsonObject {
  const reply = fields(result);
  const rows = items(reply.get("items")).map((hit) => new Map([...fields(hit)].map(([key, value]) => [key, neutralized(key, value)])));
  return new Map([...reply].map(([key, value]) => [key, key === "items" ? rows : value]));
}

function describe(verb: string, reply: JsonObject): string[] {
  if (verb === "search") {
    const hits = items(reply.get("items")).map((hit) => describeHit(fields(hit)));
    if (hits.length === 0) return ["no pages found"];
    return [wrapUntrusted(hits.map((lines) => lines.join("\n")).join("\n\n"))];
  }
  if (verb === "status") return describeStatus(reply);
  if (verb === "keep") return [reply.get("keepDays") === 0n ? "page text is kept forever" : `page text is kept for ${text(reply.get("keepDays"))} days`];
  if (verb === "delete") return [`deleted ${text(reply.get("deleted"))} page${reply.get("deleted") === 1n ? "" : "s"}`];
  const rules = describeRules(reply);
  return rules.length === 0 ? ["no rules: every page is stored"] : rules;
}

function methodFailed(context: Context, code: string, message: string): number {
  context.noteErrorCode(recordedSocketCode(code));
  if (code === "unknown_method") context.complain("ardia pages: this Ardia is too old to search page text; update Ardia");
  else if (message.startsWith("Control is off")) {
    context.complain('ardia pages: control is off in Ardia; turn on "Let the ardia command control Ardia" in Settings, then try again');
  } else context.complain(`ardia pages: ${message}`);
  return 1;
}

function ask(verb: string, parsed: Parsed): Ask {
  if (verb === "search") return searchAsk(parsed);
  if (verb === "status") return { method: "history.text.status", params: object([]) };
  if (verb === "keep") return keepAsk(parsed);
  if (verb === "delete") return deleteAsk(parsed);
  if (verb === "unlist") return { method: "history.text.rules", params: object([["remove", rulesOf(parsed)]]) };
  return { method: "history.text.rules", params: object([["list", verb], ["add", rulesOf(parsed)]]) };
}

export async function runPagesVerb(context: Context, verb: string, parsed: Parsed): Promise<number> {
  const dataDir = parsed.values.get("data_dir");
  let reply: Value;
  try {
    const { method, params } = ask(verb, parsed);
    context.committed();
    reply = await callControl(dataDir, method, params, undefined, true);
  } catch (error) {
    if (error instanceof Refused) {
      context.noteErrorCode("bad_params");
      context.complain(`ardia pages: ${error.message}`);
      return 1;
    }
    const failure = failureOf(error, context);
    if (failure === undefined) throw error;
    if (failure.kind === "method") return methodFailed(context, failure.code, failure.message);
    noteUnreachable(context, failure);
    const message = "message" in failure ? failure.message : "";
    const sent = failure.kind === "unreachable" && failure.sent && verb !== "search" && verb !== "status";
    context.complain(sent ? `ardia pages ${verb}: the connection dropped after the request went out, so it may or may not have run (${message})` : `ardia: ${message}`);
    return 2;
  }
  if (verb === "search") reply = safeResults(reply);
  if (parsed.flags.has("json")) await context.say(pretty(reply));
  else for (const line of describe(verb, fields(reply))) await context.say(line);
  return 0;
}
