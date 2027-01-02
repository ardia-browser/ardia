import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { handles, missingCredits } from "./note-credits.mjs";

const list = (name) => handles(readFileSync(new URL(`../../.github/${name}.td`, import.meta.url), "utf8"));
const thanks = (...credits) => `- **It works.** Thanks, ${credits.map(([login, number]) => `[@${login}](https://github.com/ardia-browser/ardia/pull/${number})`).join(" and ")}.`;
const by = (login, message = "Fix it") => ({ login, message, merge: false });
const PULLS = {
  12910: { login: "shivamhwp", title: "iPhone: make the tab switcher track the finger and settle like iOS (continues #12840)", body: "Continues #12840 (rebased onto `main`).", commits: [by("slukedev"), by("shivamhwp")] },
  12840: { login: "slukedev", title: "iPhone: make the tab switcher track the finger and settle like iOS", body: null, commits: [by("slukedev")] },
  9913: { login: "shivamhwp", title: "Add optional middle-click autoscroll on macOS", body: "This carries forward @deevee47’s work in https://github.com/ardia-browser/ardia/pull/8678.", commits: [] },
  8678: { login: "deevee47", title: "Autoscroll", body: "", commits: [by("deevee47")] },
  10663: { login: "araeyn", title: "Show extensions in Little Ardia", body: "This is @hariprasadiit's #9611, with their commits.", commits: [by("hariprasadiit"), by("araeyn"), { login: "passer-by", message: "Merge main", merge: true }] },
  9611: { login: "hariprasadiit", title: "Restore Little Ardia extension buttons", body: "", commits: [by("hariprasadiit")] },
  12059: { login: "Trixmas", title: "Add compact command bar mode", body: "Closes #11990", commits: [by("Trixmas"), by("shivamhwp"), by("claude")] },
  14843: { login: "mantrakp04", title: "Linux X11: a Save dialog gets the keyboard", body: "", commits: [by("mantrakp04", "Fix it\n\nCo-authored-by: Someone <12+some-one@users.noreply.github.com>\nCo-authored-by: Claude <noreply@anthropic.com>")] },
  300: { login: "narasaka", title: "Move tabs", body: "It takes over the keyboard as in #301, and continues #302.", commits: [by(null)] },
  400: { login: "shivamhwp", title: "Part two", body: "Continues #401.", commits: [by("shivamhwp"), by("someone")] },
  401: { login: "shivamhwp", title: "Part one", body: "", commits: [by("shivamhwp")] },
  302: { login: "mantrakp04", title: "Plan", body: "", commits: [] },
  20739: { login: "mantrakp04", title: "Run History benchmarks in release builds", body: "Closes #12266\nSupersedes #20627; credits @cristianuibar", commits: [by("mantrakp04")] },
  20627: { login: "cristianuibar", title: "Run History benchmarks in release builds", body: "", commits: [by("cristianuibar")] },
  20525: { login: "mantrakp04", title: "Android download address", body: "To supersede external PR https://github.com/ardia-browser/ardia/pull/20436.\nAlso superseding #20437.", commits: [by("mantrakp04")] },
  20436: { login: "alice-dev", title: "Android download address", body: "", commits: [by("alice-dev")] },
  20437: { login: "bob-dev", title: "Android download follow-up", body: "", commits: [by("bob-dev")] },
  20667: { login: "mantrakp04", title: "Expose history entry IDs", body: "Supersedes #20604 (originally contributed by @Binoui).\nOpen PRs: only #20604 (superseded by this PR) overlaps; #11062 touches something else.", commits: [by("mantrakp04")] },
  20604: { login: "Binoui", title: "Expose history entry IDs", body: "", commits: [by("Binoui")] },
  11062: { login: "Pruthvirajcodes", title: "Report documentCount on navigation events", body: "", commits: [by("Pruthvirajcodes")] },
  20724: { login: "mantrakp04", title: "Default empty algorithm query param in TOTP parser", body: "Open PRs checked: Only #20718 (and superseded #20706) in cloud-vault.\nAlso replaces it, as in #11062.", commits: [by("mantrakp04")] },
  20706: { login: "mvanhorn", title: "Accept otpauth links with empty settings", body: "", commits: [by("mvanhorn")] },
};
const github = { pull: async (number) => PULLS[number], commits: async (number) => PULLS[number].commits, team: list("TEAM"), owner: list("OWNER") };

const CASES = [
  ["the person who carried a PR over is thanked instead of its author", thanks(["shivamhwp", 12910]), ["#12910 thanks @shivamhwp, but it continues #12840: thank @slukedev"]],
  ["the author is thanked, with the link to the merged PR", thanks(["slukedev", 12910]), []],
  ["both are thanked", thanks(["shivamhwp", 12910], ["SlukeDev", 12840]), []],
  ["the author is thanked elsewhere for something else", `${thanks(["shivamhwp", 12910])}\n${thanks(["slukedev", 11088])}`, ["#12910 thanks @shivamhwp, but it continues #12840: thank @slukedev"]],
  ["the description links the PR it carries on", thanks(["shivamhwp", 9913]), ["#9913 thanks @shivamhwp, but it continues #8678: thank @deevee47"]],
  ["only the commits show who wrote it", thanks(["araeyn", 10663]), ["#10663 thanks @araeyn, but it holds their commits: thank @hariprasadiit"]],
  ["a co-author is only named in the commit message", thanks(["mantrakp04", 14843]), ["#14843 thanks @mantrakp04, but it holds their commits: thank @some-one"]],
  ["another item thanks the author for the same PR", `${thanks(["araeyn", 10663])}\n${thanks(["hariprasadiit", 10663])}`, []],
  ["another item thanks the author for the PR this one names", `${thanks(["araeyn", 10663])}\n${thanks(["hariprasadiit", 9611])}`, []],
  ["the team and tools helped on a contributor's PR", thanks(["Trixmas", 12059]), []],
  ["a helper is thanked instead of the contributor who opened the PR", thanks(["shivamhwp", 12059]), ["#12059 thanks @shivamhwp, but someone else opened it: thank @Trixmas"]],
  ["the helper and the contributor are both thanked", thanks(["Trixmas", 12059], ["shivamhwp", 12059]), []],
  ["a maintainer's PR continues their own, and thanks a contributor", thanks(["someone", 400]), []],
  ["a sentence names an issue, and the owner's PR is continued", thanks(["narasaka", 300]), []],
  ["the PR isn't there", thanks(["someone", 1]), []],
  ["nobody is thanked", "- **It works.**", []],
  ["a replacement PR written as Supersedes #N thanks the maintainer instead of the author", thanks(["mantrakp04", 20739]), ["#20739 thanks @mantrakp04, but it continues #20627: thank @cristianuibar"]],
  ["a replacement PR written as Supersedes #N thanks the contributor", thanks(["cristianuibar", 20739]), []],
  ["supersede with a PR URL and superseding #N both credit their authors", thanks(["mantrakp04", 20525]), ["#20525 thanks @mantrakp04, but it continues #20436: thank @alice-dev", "#20525 thanks @mantrakp04, but it continues #20437: thank @bob-dev"]],
  ["passive superseded in a blast-radius note does not pull in an unrelated PR", thanks(["Binoui", 20667]), []],
  ["adjectival superseded and prose replaces do not pull in unrelated PRs", thanks(["mantrakp04", 20724]), []],
];
for (const [name, notes, expected] of CASES) test(name, async () => assert.deepEqual(await missingCredits(notes, github), expected));

test("a PR a person has checked is skipped, and only that one", async () => {
  const notes = `${thanks(["shivamhwp", 12910])}\n${thanks(["shivamhwp", 9913])}`;
  assert.deepEqual(await missingCredits(notes, github, ["12910"]), ["#9913 thanks @shivamhwp, but it continues #8678: thank @deevee47"]);
});

test("many thanks are read in groups, and each problem is named once", async () => {
  let open = 0;
  let most = 0;
  const pull = async (number) => {
    most = Math.max(most, ++open);
    await null;
    open--;
    return PULLS[number];
  };
  const notes = Array.from({ length: 40 }, () => thanks(["shivamhwp", 12910])).join("\n");
  assert.equal((await missingCredits(notes, { ...github, pull })).length, 1);
  assert.ok(most <= 8, `${most} questions at once`);
});
