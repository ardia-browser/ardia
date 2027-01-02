import { expect, test } from "bun:test";
import { plural as reportPlural } from "../../src/browse/changes/report.ts";
import { findRole } from "../../src/browse/commands/find.ts";
import { type LiveNode, matchFingerprint } from "../../src/browse/flows/locators.ts";
import { interactiveListed, type Row } from "../../src/browse/snapshot/render.ts";
import { Node, plural as treePlural } from "../../src/browse/snapshot/tree.ts";
import { Element } from "../../src/browse/state/page.ts";

function find(role: string, names: string[], name: string, visible: number[] = []): Promise<unknown> {
  const nodes = names.map((text, index) => ({ nodeId: String(index + 1), ignored: false, backendDOMNodeId: index + 1, role: { value: role }, name: { value: text } }));
  const page = {
    mainFrame: "F",
    send: async () => ({ nodes }),
    sessionFor: () => null,
    resolveBackend: async (backend: number, frame: string) => new Element(frame, `O${backend}`, backend, "x"),
    elementsFrom: async () => visible.map((backend) => new Element("F", `O${backend}`, backend, "x")),
    call: async () => (visible.length > 0 ? { objectId: "LIST" } : null),
  };
  const ctx = { state: { addRef: (_page: unknown, element: Element) => `e${element.backendId}` } };
  return findRole(ctx as never, page as never, "F", role, name, false);
}

test("find names several checkboxes and switches with the right plural", async () => {
  await expect(find("checkbox", ["Send news", "Send news"], "Send news")).rejects.toThrow('2 checkboxes are named exactly "Send news"');
  await expect(find("switch", ["Dark mode", "Dark theme"], "Dark")).rejects.toThrow('2 switches have names containing "Dark"');
  await expect(find("button", ["Save", "Save"], "Save")).rejects.toThrow('2 buttons are named exactly "Save"');
});

test("find names ambiguous controls across sibilant and regular roles", async () => {
  const cases: ReadonlyArray<readonly [string, string, string]> = [
    ["textbox", "Email", "textboxes"],
    ["combobox", "Country", "comboboxes"],
    ["listbox", "Tags", "listboxes"],
    ["searchbox", "Search", "searchboxes"],
    ["menuitemcheckbox", "Auto-save", "menuitemcheckboxes"],
    ["status", "Ready", "statuses"],
    ["spinbutton", "Quantity", "spinbuttons"],
    ["CheckBox", "Agree", "CheckBoxes"],
    ["SWITCH", "Mute", "SWITCHes"],
  ];
  for (const [role, name, expected] of cases) {
    await expect(find(role, [name, name], name)).rejects.toThrow(`2 ${expected} are named exactly "${name}"`);
  }
});

test("find miss hints use the right plural for available controls", async () => {
  await expect(find("checkbox", ["Send news", "Marketing"], "Missing")).rejects.toThrow(
    'No checkbox named "Missing" on this page; the checkboxes here are: "Send news", "Marketing"',
  );
  const cases: ReadonlyArray<readonly [string, string, string]> = [
    ["switch", "Dark mode", "switches"],
    ["textbox", "Email", "textboxes"],
    ["combobox", "Country", "comboboxes"],
    ["listbox", "Tags", "listboxes"],
    ["searchbox", "Query", "searchboxes"],
    ["spinbutton", "Amount", "spinbuttons"],
  ];
  for (const [role, existing, expected] of cases) {
    await expect(find(role, [existing], "Missing")).rejects.toThrow(
      `No ${role} named "Missing" on this page; the ${expected} here are: "${existing}"`,
    );
  }
});

test("find visible-text ambiguity uses the right plural", async () => {
  const cases: ReadonlyArray<readonly [string, string, string]> = [
    ["checkbox", "Enable", "checkboxes"],
    ["switch", "Toggle", "switches"],
    ["combobox", "Pick", "comboboxes"],
    ["searchbox", "Query", "searchboxes"],
    ["spinbutton", "Count", "spinbuttons"],
  ];
  for (const [role, wanted, expected] of cases) {
    await expect(find(role, ["Option A", "Option B"], wanted, [1, 2])).rejects.toThrow(
      `2 ${expected} show the text "${wanted}"`,
    );
  }
});

test("a flow step that fits several fields uses the right plural", () => {
  const twice = (name: string) => [{ ref: "e1", role: "textbox", name }, { ref: "e2", role: "textbox", name }];
  expect(matchFingerprint({ role: "textbox", name: "Email" }, twice("Email")).why).toBe('2 textboxes are named "Email"');
  expect(matchFingerprint({ role: "textbox", name: "Email" }, twice("email")).why).toBe('2 textboxes are named "Email"');
  const cases: ReadonlyArray<readonly [string, string, string]> = [
    ["checkbox", "Accept", "checkboxes"],
    ["textbox", "Email", "textboxes"],
    ["combobox", "Country", "comboboxes"],
    ["listbox", "Items", "listboxes"],
    ["switch", "Alerts", "switches"],
    ["searchbox", "Filter", "searchboxes"],
    ["status", "Saved", "statuses"],
    ["spinbutton", "Rows", "spinbuttons"],
  ];
  for (const [role, name, expected] of cases) {
    const exactNodes: LiveNode[] = [
      { ref: "e1", role, name },
      { ref: "e2", role, name },
    ];
    const looseNodes: LiveNode[] = [
      { ref: "e1", role, name: name.toLowerCase() },
      { ref: "e2", role, name: `  ${name.toLowerCase()}  ` },
    ];
    expect(matchFingerprint({ role, name }, exactNodes).why).toBe(`2 ${expected} are named "${name}"`);
    expect(matchFingerprint({ role, name }, looseNodes).why).toBe(`2 ${expected} are named "${name}"`);
  }
  expect(matchFingerprint({ role: "checkbox", name: "Accept" }, []).why).toBe("no checkbox on the page");
  expect(matchFingerprint({ role: "switch", name: "Dark" }, [{ ref: "e1", role: "switch", name: "Light" }]).why).toBe('no switch named "Dark"');
});

test("snapshot disabled runs use the right plural for checkboxes, switches, and buttons", () => {
  const run = (role: string, prefix: string, disabledCount: number): Row[] =>
    Array.from({ length: 12 }, (_, index): Row => [0, new Node(role, `${prefix} ${index}`, "", new Map([["disabled", index < disabledCount]]))]);
  const rows: Row[] = [
    ...run("checkbox", "Box", 3),
    ...run("switch", "Toggle", 4),
    ...run("button", "Button", 3),
  ];
  const lines = interactiveListed(rows, false).map((item) => item.text);
  expect(lines).toContain("- 3 disabled checkboxes (Box 0 … Box 2)");
  expect(lines).toContain("- 4 disabled switches (Toggle 0 … Toggle 3)");
  expect(lines).toContain("- 3 disabled buttons (Button 0 … Button 2)");
});

test("plural helper is shared and handles singular, zero, and plural forms", () => {
  expect(reportPlural).toBe(treePlural);
  const cases: ReadonlyArray<readonly [string, string]> = [
    ["checkbox", "checkboxes"],
    ["textbox", "textboxes"],
    ["combobox", "comboboxes"],
    ["listbox", "listboxes"],
    ["switch", "switches"],
    ["searchbox", "searchboxes"],
    ["menuitemcheckbox", "menuitemcheckboxes"],
    ["status", "statuses"],
    ["search", "searches"],
    ["spinbutton", "spinbuttons"],
    ["button", "buttons"],
    ["CheckBox", "CheckBoxes"],
    ["SWITCH", "SWITCHes"],
  ];
  for (const [role, expected] of cases) {
    expect(reportPlural(role, 1)).toBe(role);
    expect(reportPlural(role, 0)).toBe(expected);
    expect(reportPlural(role, 2)).toBe(expected);
  }
});
