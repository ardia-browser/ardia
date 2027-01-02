import assert from "node:assert/strict";
import { test } from "bun:test";
import { freeText, onlyPlaceholders, scrub } from "../src/scrub.ts";
import { oracle } from "./oracle-fixtures.ts";

type Row = [string, string, boolean, [string, boolean][]];

test("scrub, free_text and only_placeholders match Python on a mixed corpus", () => {
  const { limits, rows } = oracle<{ limits: number[]; rows: Row[] }>("scrub");
  assert.equal(rows.length, 432);
  for (const [text, scrubbed, placeholders, free] of rows) {
    assert.equal(scrub(text), scrubbed, `scrub ${JSON.stringify(text)}`);
    assert.equal(onlyPlaceholders(text), placeholders, `only_placeholders ${JSON.stringify(text)}`);
    limits.forEach((limit, at) => assert.deepEqual(freeText(text, limit), free[at], `free_text ${limit} ${JSON.stringify(text)}`));
  }
});

test("scrub redacts Windows home paths across shapes while keeping prose and idempotency", () => {
  const cases: [string, string][] = [
    [String.raw`crash in C:\Users\jane\AppData\Local\Ardia`, String.raw`crash in C:\Users\<user>\AppData\Local\Ardia`],
    [String.raw`d:\users\Jane Doe\Logs`, String.raw`d:\users\<user>\Logs`],
    [String.raw`C:\\Users\\jane\\Logs`, String.raw`C:\\Users\\<user>\\Logs`],
    [String.raw`{"path":"C:\\Users\\Jane Doe\\AppData"}`, String.raw`{"path":"C:\\Users\\<user>\\AppData"}`],
    [String.raw`{"path":"C:\\Users\\Jane Doe"}`, String.raw`{"path":"C:\\Users\\<user>"}`],
    [String.raw`\\?\C:\Users\jane\AppData`, String.raw`\\?\C:\Users\<user>\AppData`],
    [String.raw`\\?\C:\Users\Jane (Doe)\Logs`, String.raw`\\?\C:\Users\<user>\Logs`],
    [String.raw`\\.\C:\Users\jane\Logs`, String.raw`\\.\C:\Users\<user>\Logs`],
    [String.raw`\\\\?\\C:\\Users\\jane\\Logs`, String.raw`\\\\?\\C:\\Users\\<user>\\Logs`],
    [String.raw`\\server\Users\jane\Logs`, String.raw`\\server\Users\<user>\Logs`],
    [String.raw`\\server\share\Users\Jane Doe\AppData`, String.raw`\\server\share\Users\<user>\AppData`],
    [String.raw`\\server\C$\Users\Jane Doe\AppData`, String.raw`\\server\C$\Users\<user>\AppData`],
    [String.raw`\\?\UNC\server\share\Users\jane\AppData`, String.raw`\\?\UNC\server\share\Users\<user>\AppData`],
    [String.raw`\\?\UNC\server\Users\Jane Doe\Logs`, String.raw`\\?\UNC\server\Users\<user>\Logs`],
    [String.raw`\\\\server\\Users\\jane\\Logs`, String.raw`\\\\server\\Users\\<user>\\Logs`],
    [String.raw`\\\\?\\UNC\\server\\C$\\Users\\jane\\Logs`, String.raw`\\\\?\\UNC\\server\\C$\\Users\\<user>\\Logs`],
    ["C:/Users/Jane Doe/Logs", "C:/Users/<user>/Logs"],
    [String.raw`C:\Users\Jane Doe/Logs`, String.raw`C:\Users\<user>/Logs`],
    ["file:///C:/Users/jane/Logs", "file:///C:/Users/<user>/Logs"],
    ["file:///C:/Users/jane/Logs?token=abc#frag", "file:///C:/Users/<user>/Logs?<redacted>"],
    ["file:///C:/Users/Jane%20Doe/Logs", "file:///C:/Users/<user>/Logs"],
    ["file:///C:/Users/Jane Doe/Logs", "file:///C:/Users/<user>/Logs"],
    ["file://localhost/C:/Users/jane/Logs", "file://localhost/C:/Users/<user>/Logs"],
    [String.raw`C:\Users\Doe, Jane\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\Jane;Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\O'Brien\Logs`, String.raw`C:\Users\<user>\Logs`],
    ["C:\\Users\\José García\\AppData\\Local", "C:\\Users\\<user>\\AppData\\Local"],
    ["C:\\Users\\Zoë\\Logs", "C:\\Users\\<user>\\Logs"],
    ["C:\\Users\\Иван\\AppData", "C:\\Users\\<user>\\AppData"],
    [String.raw`C:\Users\jane.doe\AppData`, String.raw`C:\Users\<user>\AppData`],
    ["C:\\Users\\李 and E:\\Users\\bob", "C:\\Users\\<user> and E:\\Users\\<user>"],
    [String.raw`"C:\Users\Jane Doe"`, String.raw`"C:\Users\<user>"`],
    [String.raw`'C:\Users\Jane Doe'`, String.raw`'C:\Users\<user>'`],
    ["`C:\\Users\\Jane Doe`", "`C:\\Users\\<user>`"],
    [String.raw`'C:\Users\O'Brien'`, String.raw`'C:\Users\<user>'`],
    [String.raw`'C:\Users\O'Brien\Logs'`, String.raw`'C:\Users\<user>\Logs'`],
    [String.raw`cannot open C:\Users\John Smith: access is denied`, String.raw`cannot open C:\Users\<user>: access is denied`],
    [String.raw`C:\Users\Mary Jane Watson: exception`, String.raw`C:\Users\<user>: exception`],
    [String.raw`C:\Users\John Smith> ardia --version`, String.raw`C:\Users\<user>> ardia --version`],
    [String.raw`C:\Users\Jane Doe|next`, String.raw`C:\Users\<user>|next`],
    [String.raw`C:\Users\Jane Doe*`, String.raw`C:\Users\<user>*`],
    [String.raw`C:\Users\Jane Doe?`, String.raw`C:\Users\<user>?`],
    [String.raw`Opening C:\Users\jane crashes every time`, String.raw`Opening C:\Users\<user> crashes every time`],
    [String.raw`Opening C:\Users\jane crashes every time: see log`, String.raw`Opening C:\Users\<user> crashes every time: see log`],
    [String.raw`C:\Users\Dr. Jane Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\Jane Jr. Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\jane smith. doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\jane password=?hunter2`, String.raw`C:\Users\<user> password=<redacted>`],
    ["C:\\Users\\Jane\u00a0Alice Smith\\Logs", "C:\\Users\\<user>\\Logs"],
    [String.raw`C:\Users\Jane  (Alice) Smith\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\Jane van der de la Cruz Silva\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\Li An Bo Di Fu He Wu\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\'t Alice Hooft\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\'t Hooft\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`See C:\Users\'t Hooft. Next sentence.`, String.raw`See C:\Users\<user>. Next sentence.`],
    [String.raw`Opening C:\Users\'t crashes every time`, String.raw`Opening C:\Users\<user> crashes every time`],
    [String.raw`'C:\Users\D'Angelo'`, String.raw`'C:\Users\<user>'`],
    [String.raw`C:\Users\jane@example.com Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`Opening C:\Users\jane crashes when visiting example.com/foo`, String.raw`Opening C:\Users\<user> crashes when visiting example.com/foo`],
    [String.raw`See C:\Users\jane. Next sentence mentions config/settings.json`, String.raw`See C:\Users\<user>. Next sentence mentions config/settings.json`],
    [String.raw`C:\Users\sk-abcdefghijklmnop Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\password=abcdef123 Mary Jane\Logs`, String.raw`C:\Users\<user>\Logs`],
    ["C:\\Users\\Jane " + "é".repeat(125) + " Alice Smith\\Logs", "C:\\Users\\<user>\\Logs"],
    [String.raw`See C:\Users\jane. Next sentence.`, String.raw`See C:\Users\<user>. Next sentence.`],
    [String.raw`See C:\Users\jane. Next sentence: error`, String.raw`See C:\Users\<user>. Next sentence: error`],
    [String.raw`C:\Users\jane. Next sentence: error`, String.raw`C:\Users\<user>. Next sentence: error`],
    [String.raw`See C:\Users\Jane Doe. Next sentence.`, String.raw`See C:\Users\<user>. Next sentence.`],
    [String.raw`See C:\Users\Jane Doe. Next sentence: error`, String.raw`See C:\Users\<user>. Next sentence: error`],
    [String.raw`See C:\Users\Jane Doe (Windows 11)`, String.raw`See C:\Users\<user> (Windows 11)`],
    [String.raw`See C:\Users\Maria de la Cruz (Windows 11)`, String.raw`See C:\Users\<user> (Windows 11)`],
    [String.raw`See C:\Users\J. Doe. Next sentence.`, String.raw`See C:\Users\<user>. Next sentence.`],
    [String.raw`See C:\Users\Jane. Next sentence.`, String.raw`See C:\Users\<user>. Next sentence.`],
    [String.raw`C:\Users\jane (Windows 11)`, String.raw`C:\Users\<user> (Windows 11)`],
    [String.raw`See C:\Users\Jane D:\Logs`, String.raw`See C:\Users\<user> D:\Logs`],
    [String.raw`failed to open \Users\jane\config.json`, String.raw`failed to open \Users\<user>\config.json`],
    [String.raw`failed to open \Users\Jane Doe\config.json`, String.raw`failed to open \Users\<user>\config.json`],
    [String.raw`{"path":"\\Users\\jane\\AppData"}`, String.raw`{"path":"\\Users\\<user>\\AppData"}`],
    [String.raw`\\Users\\jane\\AppData`, String.raw`\\Users\\<user>\\AppData`],
    [String.raw`path=\Users\jane\config.json`, String.raw`path=\Users\<user>\config.json`],
    [String.raw`\\server\Users/jane`, String.raw`\\server\Users/<user>`],
    [String.raw`\\server\Users/Jane Doe/Logs`, String.raw`\\server\Users/<user>/Logs`],
    [String.raw`\\Users\jane\Logs`, String.raw`\\Users\jane\Logs`],
    [String.raw`(C:\Users\jane)`, String.raw`(C:\Users\<user>)`],
    [String.raw`crash in C:\Users\jane and /home/bob/x`, String.raw`crash in C:\Users\<user> and /home/<user>/x`],
    [String.raw`C:\Users\[user] when opening a tab`, String.raw`C:\Users\[user] when opening a tab`],
    [String.raw`C:\Users\<user> when opening a tab`, String.raw`C:\Users\<user> when opening a tab`],
    [String.raw`See C:\Users\[user]. Next`, String.raw`See C:\Users\[user]. Next`],
    [String.raw`(C:\Users\[user])`, String.raw`(C:\Users\[user])`],
    [String.raw`C:\Users\[user].smith\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\<user>.smith\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\[user],Jr\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\[user]2\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\<user>2\Logs`, String.raw`C:\Users\<user>\Logs`],
    ["/Users/[user]/Logs", "/Users/[user]/Logs"],
    ["/Users/[user]. Next", "/Users/[user]. Next"],
    ["(/Users/[user])", "(/Users/[user])"],
    ["/Users/[user].smith/Logs", "/Users/<user>/Logs"],
    ["/Users/<user>.smith/Logs", "/Users/<user>/Logs"],
    ["/Users/[user],jr/Logs", "/Users/<user>/Logs"],
    ["/Users/[user]2/Logs", "/Users/<user>/Logs"],
    ["/Users/<user>2/Logs", "/Users/<user>/Logs"],
    ["https://users/docs/index.html", "https://users/docs/index.html"],
    ["https://example.com/users/123/profile", "https://example.com/users/123/profile"],
    ["a://users/docs/index.html", "a://users/docs/index.html"],
    ["http-s://users/docs/index.html", "http-s://users/docs/index.html"],
    [String.raw`C:\Projects\Users\guide.md`, String.raw`C:\Projects\Users\guide.md`],
    [String.raw`C:\\Projects\\Users\\guide.md`, String.raw`C:\\Projects\\Users\\guide.md`],
    [String.raw`\\?\C:\Projects\Users\guide.md`, String.raw`\\?\C:\Projects\Users\guide.md`],
    [String.raw`"\\Projects\\Users\\guide.md"`, String.raw`"\\Projects\\Users\\guide.md"`],
    [String.raw`\\.\Users\guide.md`, String.raw`\\.\Users\guide.md`],
    [String.raw`\\?\UNC\Users\guide.md`, String.raw`\\?\UNC\Users\guide.md`],
    [String.raw`C:\Users`, String.raw`C:\Users`],
    ["C:\\Users\\", "C:\\Users\\"],
    [String.raw`C:\Users\..\Windows`, String.raw`C:\Users\..\Windows`],
    [String.raw`C:\Users\.\Logs`, String.raw`C:\Users\.\Logs`],
  ];
  for (const [input, expected] of cases) {
    assert.equal(scrub(input), expected, input);
    assert.equal(scrub(expected), expected, expected);
  }
  for (const [input, expected] of [
    [String.raw`failed in C:\Users\Dr. Jane Doe\Logs`, String.raw`failed in C:\Users\<user>\Logs`],
    [String.raw`failed in C:\Users\Jane Jr. Doe\Logs`, String.raw`failed in C:\Users\<user>\Logs`],
    ["C:\\Users\\Jane\u00a0Alice Smith\\Logs", "C:\\Users\\<user>\\Logs"],
    [String.raw`C:\Users\Jane  (Alice) Smith\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\Li An Bo Di Fu He Wu\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\'t Hooft\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\jane@example.com Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\sk-abcdefghijklmnop Doe\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`C:\Users\password=abcdef123 Mary Jane\Logs`, String.raw`C:\Users\<user>\Logs`],
    [String.raw`Opening C:\Users\jane crashes when visiting example.com/foo`, String.raw`Opening C:\Users\<user> crashes when visiting example.com/foo`],
    ["C:\\Users\\Jane " + "é".repeat(125) + " Alice Smith\\Logs", "C:\\Users\\<user>\\Logs"],
  ] as [string, string][]) {
    assert.deepEqual(freeText(input, 200), [expected, false], input);
  }
  const adversarial = `${"C:\\Users\\".repeat(400)}${"a ".repeat(2000)}\\Logs`;
  const started = performance.now();
  scrub(adversarial);
  assert.ok(performance.now() - started < 500);
});
