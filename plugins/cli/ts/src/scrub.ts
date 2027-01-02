import { isSpaceCode, trimSpace } from "./util/space.ts";
import { unicodeRegex } from "./util/regex.ts";
import { codePoints, decimalDigit, isDecimal, joinCodePoints } from "./util/codepoints.ts";

const QUOTED_VALUE = String.raw`r?"""[\s\S]*?(?:"""|\Z)|r?\'\'\'[\s\S]*?(?:\'\'\'|\Z)|\\"(?:[^\\]|\\(?!"))*(?:\\"|\Z)` +
  String.raw`|"(?:[^"\\]|\\[\s\S]?)*(?:"|\Z)|\'(?:[^\'\\]|\\[\s\S]?)*(?:\'|\Z)|` + "`[^`]*(?:`|\\Z)";
const AUTH_SCHEME = String.raw`(?:bearer|basic|token|negotiate|ntlm|hoba|mutual|aws4-hmac-sha256)`;
const CREDENTIAL = String.raw`(?=[A-Za-z0-9._~+/=-]*[0-9._~+/=-]|[A-Za-z]{20})[A-Za-z0-9._~+/=-]+`;
const SECRET_KEY =
  String.raw`[A-Za-z0-9_.-]*(?:password|passwd|pwd|passphrase|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key` +
  String.raw`|credentials?|session[_-]?(?:id|key|token|secret)|sessionid|auth[_-]?(?:token|key|code)|cookie|signature|otp)[A-Za-z0-9_-]*`;

const URL = unicodeRegex(String.raw`\b([a-zA-Z][a-zA-Z0-9+.-]{1,15}://)([^\s/?#<>"'` + "`" + String.raw`@]*@)?([^\s/?#<>"'` + "`" + String.raw`]*)([^\s?#<>"'` + "`" + String.raw`]*)([?#][^\s<>"'` + "`" + String.raw`]*)?`, "g");
const EMAIL = unicodeRegex(String.raw`[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}`, "g");
const PRIVATE_KEY_BLOCK = unicodeRegex(String.raw`-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\Z)`, "g");
const KNOWN_SECRET = unicodeRegex(
  String.raw`(?<![A-Za-z0-9_-])(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9_-]{16,}|sk_(?:live|test)_[A-Za-z0-9]{10,}` +
    String.raw`|[pr]k_(?:live|test)_[A-Za-z0-9]{10,}|xox[abposre]-[A-Za-z0-9-]{10,}|glpat-[A-Za-z0-9_-]{16,}|npm_[A-Za-z0-9]{30,}` +
    String.raw`|(?:AKIA|ASIA)[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{30,}|ya29\.[0-9A-Za-z_-]{20,}|hf_[A-Za-z0-9]{30,}` +
    String.raw`|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,})`,
  "g",
);
const DIGEST = unicodeRegex(String.raw`(?i)\bdigest(\s+)(?:[a-z][a-z0-9-]*\s*=\s*(?:` + QUOTED_VALUE + String.raw`|[^,\s]+)(?:\s*,\s*)?)+`, "g");
const HEADER = unicodeRegex(
  String.raw`(?i)(?<![A-Za-z0-9-])((?:proxy-)?authorization|(?:set-)?cookie|x-[a-z0-9-]*(?:token|key|secret|auth|session|password)[a-z0-9-]*` +
    String.raw`|api-key|private-token)(["'` + "`" + String.raw`]?\s*:[ \t]*)((?:` + AUTH_SCHEME + String.raw`[ \t]+)?(?:` + QUOTED_VALUE +
    String.raw`|(?:[^\r\n'"` + "`" + String.raw`]|"[^"\r\n]*")+))`,
  "g",
);
const SCHEME_VALUE = unicodeRegex(String.raw`(?i)(?<![A-Za-z0-9])(bearer|basic)([ \t]+)(` + QUOTED_VALUE + "|" + CREDENTIAL + ")", "g");
const KEY_VALUE = unicodeRegex(
  String.raw`(?i)(?<![A-Za-z0-9_.-])(\\?["'` + "`" + String.raw`]?` + SECRET_KEY + String.raw`\\?["'` + "`" + String.raw`]?\]?)(\s*(?:=>|:=|=|:)\s*)((?:` +
    AUTH_SCHEME + String.raw`\s+)?(?:` + QUOTED_VALUE + String.raw`|[^\s,;&'"` + "`" + String.raw`<>(){}\[\]]+))`,
  "g",
);
const SECRET_FLAG = unicodeRegex(String.raw`(?i)(?<![A-Za-z0-9_-])(--?` + SECRET_KEY + String.raw`)([ \t]+)(` + QUOTED_VALUE + String.raw`|[^\s'"` + "`" + "]+)", "g");
const USER_FLAG = unicodeRegex(String.raw`(?<!\S)(-u|--user|--proxy-user)([ \t]+|=)(` + QUOTED_VALUE + String.raw`|[^\s'"` + "`" + "]+)", "g");
const COOKIE_PAIR = unicodeRegex(
  String.raw`(?i)(?<![A-Za-z0-9_.-])((?:session|sess|sid|connect\.sid|phpsessid|jsessionid|asp\.net_sessionid|csrftoken|xsrf-token` +
    String.raw`|_[a-z0-9_]*session[a-z0-9_]*))(=)([^\s;,&'"` + "`" + "]+)",
  "g",
);
const REDACTED = "<redacted>";
const PLACEHOLDER_SOURCE = String.raw`<(?:redacted|secret|email|number|user)>`;
const PLACEHOLDER = unicodeRegex(PLACEHOLDER_SOURCE, "g");
const WHOLE_PLACEHOLDER = unicodeRegex(`^(?:${PLACEHOLDER_SOURCE})$`);
const LONG_TOKEN = unicodeRegex(
  String.raw`(?<![A-Za-z0-9_+/=-])(?=[A-Za-z0-9_+/=-]*\d)(?=[A-Za-z0-9_+/=-]*[A-Za-z])[A-Za-z0-9_+/=-]{32,}(?![A-Za-z0-9_+/=-])`,
  "g",
);
const CARD_NUMBER = unicodeRegex(String.raw`(?<![\d-])\d(?:[ -]?\d){12,18}(?![\d-])`, "g");
const HOME_PATH = unicodeRegex(
  String.raw`(/Users/|/home/)(?!(?:<user>|\[user\])(?=[\\/\s'"` + "`" + String.raw`<>]|\Z|[.,;:!?)\]}]+(?:[\s"'` + "`" + String.raw`<>]|\Z)))[^/\s'"` + "`]+",
  "g",
);
const CONTROL = /[\x00-\x08\x0b-\x1f\x7f]/gu;
const LETTER_OR_DIGIT = /[\p{L}\p{N}]/u;
const SCRUB_WINDOW = 4;
const TRAILING_SPACE = unicodeRegex(String.raw`\s+\Z`);

function luhnValid(digits: string[]): boolean {
  let total = 0;
  digits
    .slice()
    .reverse()
    .forEach((ch, index) => {
      const value = (decimalDigit(ch) ?? 0) * (index % 2 ? 2 : 1);
      total += value > 9 ? value - 9 : value;
    });
  return total % 10 === 0;
}

function scrubCard(match: string): string {
  return luhnValid(codePoints(match).filter(isDecimal)) ? "<number>" : match;
}

function keepName(_whole: string, name: string, between: string): string {
  return `${name}${between}${REDACTED}`;
}

function scrubUrl(_whole: string, scheme: string, _login: string | undefined, host: string, path: string, rest: string | undefined): string {
  return `${scheme}${host}${path}${rest ? `?${REDACTED}` : ""}`;
}

function rfindSpace(points: string[]): number {
  for (let index = points.length - 1; index >= 0; index -= 1) {
    const ch = points[index];
    if (ch === " " || ch === "\n" || ch === "\t") return index;
  }
  return -1;
}

export function wholeWords(text: string, limit: number): string {
  const points = codePoints(text);
  if (points.length <= limit) return text;
  const cut = points.slice(0, limit);
  const space = rfindSpace(cut);
  return space > 0 ? joinCodePoints(cut.slice(0, space)) : "";
}

const WIN_TAIL = ".,;:!?)]}";
const WIN_HOME_PREFIX =
  /(?:(?<![A-Za-z0-9_.:\\])(?:\\\\[?.]\\[A-Za-z]:\\|\\\\\\\\[?.]\\\\[A-Za-z]:\\\\)|(?<![A-Za-z0-9_.+-])(?:file:\/\/(?:[^/\s"'`<>\\]*\/)?[A-Za-z]:\/|[A-Za-z]:(?:\\(?!\\)|\\\\(?!\\)|\/(?!\/)))|(?<![A-Za-z0-9_.:\\])(?:\\\\(?:[?.]\\unc\\)?(?!\.+\\|unc\\)[^\\/:*?"<>|\s'`]+\\(?:(?!\.+\\)[^\\/:*?"<>|\s'`]+\\)?|\\\\\\\\(?:[?.]\\\\unc\\\\)?(?!\.+\\\\|unc\\\\)[^\\/:*?"<>|\s'`]+\\\\(?:(?!\.+\\\\)[^\\/:*?"<>|\s'`]+\\\\)?)|(?:(?<=^)|(?<=[\s"'`(\[{=]))(?:\\(?!\\)|\\\\(?!\\)))users(?:\\\\(?!\\)|\\(?!\\)|\/(?!\/))/gi;
const WIN_BARE_TOKEN = /'?[^\s\x00-\x1f\x7f\\/:*?"<>|"'`]+(?:'[^\s\x00-\x1f\x7f\\/:*?"<>|"'`]+)*/y;
const WIN_BARE_NEXT = / +(?:(?:de|del|della|da|do|dos|das|la|las|los|le|du|di|van|von|der|den|ten|ter|al|bin|ibn) +){0,3}(\p{Lu}[\p{L}\p{N}._-]*(?:'[\p{L}\p{N}._-]+)*)/yu;
const WIN_INIT = /^\p{Lu}\.$/u;
const WIN_SKIP = /^(?:(\[user\]|<user>)(?:[.,;:!?)\]}]+(?:[\s"'`<>]|$)|[\s"'`<>\\/|*?]|$)|(\.+)(?:[\s\\/]|$))/;
const WIN_GEN_PH = /(?:<secret>|<token>|<redacted>)/y;
const genPh = (t: string, i: number) => ((WIN_GEN_PH.lastIndex = i), WIN_GEN_PH.exec(t)?.[0].length ?? 0);
const isCtrl = (c: number) => c <= 0x1f || c === 0x7f;
const isPh = (s: string) => s === "[user]" || s === "<user>";
const cpAt = (t: string, i: number) => (i >= 0 && i < t.length ? String.fromCodePoint(t.codePointAt(i) as number) : undefined);
const trimTail = (t: string, s: number, e: number) => { while (e > s && !isPh(t.slice(s, e)) && WIN_TAIL.includes(t[e - 1] as string)) e -= 1; return e; };
function bareWinEnd(t: string, ns: number, from: number): number | undefined {
  WIN_BARE_TOKEN.lastIndex = from;
  let cur = from + (WIN_BARE_TOKEN.exec(t)?.[0].length ?? 0);
  let end = trimTail(t, ns, cur);
  if (end <= ns || !(end === cur || WIN_INIT.test(t.slice(ns, cur))) || !/^(?:\p{Lu}|')/u.test(t.slice(ns, end))) return end > ns ? end : undefined;
  for (let count = 1; count < 6; count += 1) {
    WIN_BARE_NEXT.lastIndex = cur;
    const m = WIN_BARE_NEXT.exec(t);
    if (!m) break;
    const [raw, rawEnd] = [m[1] as string, cur + m[0].length];
    if (t[rawEnd] === ":" && (t[rawEnd + 1] === "\\" || t[rawEnd + 1] === "/")) break;
    [end, cur] = [trimTail(t, rawEnd - raw.length, rawEnd), rawEnd];
    if (end < rawEnd && !WIN_INIT.test(raw)) break;
  }
  return end;
}
function winNameEnd(t: string, ns: number, from: number, esc: boolean, sep: string, q: string | undefined, eq: boolean): number | undefined {
  const quoted = q !== undefined;
  let [sp, words, sent, prev] = [false, 1, false, undefined as string | undefined];
  for (let i = from, seen = 0; i < t.length && seen < 256; seen += 1) {
    const ph = genPh(t, i);
    if (ph) { if (sp) { words += 1; sp = false; } prev = ">"; i += ph; continue; }
    const ch = cpAt(t, i) as string;
    const [code, next] = [ch.codePointAt(0) as number, cpAt(t, i + ch.length)];
    if (isCtrl(code) || code === 60 || code === 0x85 || code === 0x2028 || code === 0x2029) break;
    if (isSpaceCode(code)) {
      if (sp || ch !== " " || prev === "." || prev === "!") sent = true;
      sp = true;
      i += ch.length;
      continue;
    }
    const apos = !sp && prev !== undefined && next !== undefined && LETTER_OR_DIGIT.test(prev) && LETTER_OR_DIGIT.test(next);
    const cap = quoted && ch === q && !(ch === "'" && apos) ? Infinity
      : esc && t.startsWith("\\\\", i) ? Infinity
      : esc && eq && ch === "\\" && next === '"' ? Infinity
      : !esc && (ch === "\\" || (ch === "/" && next !== "/")) ? (ch === sep ? Infinity : 3)
      : ":>|*?".includes(ch) && !(ch === ":" && (next === "\\" || next === "/")) ? (ch === ":" ? 3 : 4)
      : undefined;
    if (cap !== undefined) {
      if (!sp && i > ns && (quoted || (words <= cap && !(sent && Number.isFinite(cap))))) return i;
      break;
    }
    if (ch === '"' || ch === "\\" || ch === "/" || ch === ":" || (!quoted && ch === "`")) break;
    if (sp) { words += 1; sp = false; }
    prev = ch;
    i += ch.length;
  }
  return bareWinEnd(t, ns, from);
}
export function redactWindowsHomePaths(text: string): string {
  WIN_HOME_PREFIX.lastIndex = 0;
  let [out, copied] = ["", 0];
  for (let m = WIN_HOME_PREFIX.exec(text); m !== null; m = WIN_HOME_PREFIX.exec(text)) {
    const [hit, ps, esc] = [m[0], m.index, m[0].endsWith("\\\\")];
    const ns = ps + hit.length;
    if (esc !== /\\\\users/i.test(hit) || ns >= text.length) { WIN_HOME_PREFIX.lastIndex = Math.max(ps + 1, ns - 6); continue; }
    const skip = WIN_SKIP.exec(text.slice(ns));
    if (skip) { WIN_HOME_PREFIX.lastIndex = ns + (skip[1] ?? skip[2] ?? "").length; continue; }
    const prev = ps > 0 ? text[ps - 1] : undefined;
    const q = prev === '"' || prev === "'" || prev === "`" ? prev : undefined;
    const [hasPh, first] = [text.startsWith("<user>", ns), text[ns] as string];
    if (!hasPh && !genPh(text, ns) && (isSpaceCode(first.charCodeAt(0)) || isCtrl(first.charCodeAt(0)) || "\\/\"`:<>|*?".includes(first) || (first === "'" && q === "'"))) { WIN_HOME_PREFIX.lastIndex = ns; continue; }
    const eq = q === '"' && ps >= 2 && text[ps - 2] === "\\" && (ps < 3 || text[ps - 3] !== "\\");
    const end = winNameEnd(text, ns, hasPh ? ns + 6 : ns, esc, hit.endsWith("/") ? "/" : "\\", q, eq);
    if (end !== undefined && !isPh(text.slice(ns, end)) && /[^.]/.test(text.slice(ns, end))) {
      out += `${text.slice(copied, ns)}<user>`;
      copied = end;
    }
    WIN_HOME_PREFIX.lastIndex = end ?? ns;
  }
  return copied === 0 ? text : out + text.slice(copied);
}

export function scrub(input: string): string {
  let text = input.replace(CONTROL, " ");
  text = text.replace(PRIVATE_KEY_BLOCK, REDACTED);
  text = text.replace(DIGEST, (_whole, spaces: string) => `Digest${spaces}${REDACTED}`);
  text = text.replace(HEADER, keepName);
  text = text.replace(URL, scrubUrl);
  text = text.replace(KEY_VALUE, keepName);
  text = text.replace(SECRET_FLAG, keepName);
  text = text.replace(USER_FLAG, keepName);
  text = text.replace(COOKIE_PAIR, keepName);
  text = text.replace(SCHEME_VALUE, (whole: string, name: string, between: string, value: string) =>
    WHOLE_PLACEHOLDER.test(value) ? whole : keepName(whole, name, between),
  );
  text = text.replace(KNOWN_SECRET, "<secret>");
  text = redactWindowsHomePaths(text);
  text = text.replace(EMAIL, "<email>");
  text = text.replace(LONG_TOKEN, "<secret>");
  text = text.replace(CARD_NUMBER, scrubCard);
  text = text.replace(HOME_PATH, (_whole, prefix: string) => `${prefix}<user>`);
  return trimSpace(text);
}

export function onlyPlaceholders(text: string): boolean {
  return !LETTER_OR_DIGIT.test(text.replace(PLACEHOLDER, " "));
}

export function freeText(text: string, limit: number): [string, boolean] {
  const clipped = codePoints(text).length > limit * SCRUB_WINDOW;
  const scrubbed = scrub(wholeWords(text, limit * SCRUB_WINDOW));
  const points = codePoints(scrubbed);
  if (points.length <= limit) return [scrubbed, clipped];
  const kept = wholeWords(scrubbed, limit).replace(TRAILING_SPACE, "");
  return [kept || joinCodePoints(points.slice(0, limit)), true];
}
