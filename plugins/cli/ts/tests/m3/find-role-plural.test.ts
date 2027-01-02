import { expect, test } from "bun:test";
import { findRole } from "../../src/browse/commands/find.ts";
import { matchFingerprint } from "../../src/browse/flows/locators.ts";

function find(role: string, names: string[], name: string): Promise<unknown> {
  const nodes = names.map((text, index) => ({ backendDOMNodeId: index + 1, role: { value: role }, name: { value: text } }));
  const page = {
    send: async () => ({ nodes }),
    sessionFor: () => null,
    resolveBackend: async (backend: number) => ({ backend }),
    call: async () => [],
  };
  const ctx = { state: { addRef: (_page: unknown, element: { backend: number }) => `e${element.backend}` } };
  return findRole(ctx as never, page as never, "F", role, name, false);
}

test("find names several checkboxes and switches with the right plural", async () => {
  await expect(find("checkbox", ["Send news", "Send news"], "Send news")).rejects.toThrow('2 checkboxes are named exactly "Send news"');
  await expect(find("switch", ["Dark mode", "Dark theme"], "Dark")).rejects.toThrow('2 switches have names containing "Dark"');
  await expect(find("button", ["Save", "Save"], "Save")).rejects.toThrow('2 buttons are named exactly "Save"');
});

test("a flow step that fits several fields uses the right plural", () => {
  const twice = (name: string) => [{ ref: "e1", role: "textbox", name }, { ref: "e2", role: "textbox", name }];
  expect(matchFingerprint({ role: "textbox", name: "Email" }, twice("Email")).why).toBe('2 textboxes are named "Email"');
  expect(matchFingerprint({ role: "textbox", name: "Email" }, twice("email")).why).toBe('2 textboxes are named "Email"');
});
