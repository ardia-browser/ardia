import assert from "node:assert/strict";
import { test } from "node:test";
import { handleMcpRequest } from "./mcp-server.ts";

async function rpc(method: string, params: Record<string, unknown> = {}) {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method, params });
  const request = new Request("https://dash.ardia.dev/mcp", { method: "POST", headers: { "Content-Type": "application/json" }, body });
  const response = await handleMcpRequest(request, async () => ({ ok: true, email: "admin@ardia.dev", method: "token" }));
  return (await response.json()).result;
}

async function promptText(name: string, args: Record<string, unknown>): Promise<string> {
  return (await rpc("prompts/get", { name, arguments: args })).messages[0].content.text;
}

test("the retention prompt asks for 30 days when the range is left blank", async () => {
  for (const args of [{}, { range: "" }, { range: "  " }, { range: null }]) {
    assert.match(await promptText("find_retention_drivers", args), /range="30d"/, JSON.stringify(args));
  }
  assert.match(await promptText("find_retention_drivers", { range: "90d" }), /range="90d"/);
});

test("every optional prompt argument reads the same blank as left out, and is used when given", async () => {
  const { prompts } = (await rpc("prompts/list")) as { prompts: { name: string; arguments: { name: string; required: boolean }[] }[] };
  const optional = prompts.flatMap((prompt) => prompt.arguments.filter((arg) => !arg.required).map((arg) => [prompt.name, arg.name] as const));
  assert.ok(optional.length > 0);
  for (const [prompt, arg] of optional) {
    const omitted = await promptText(prompt, {});
    for (const blank of ["", " ", "\t\n"]) {
      assert.equal(await promptText(prompt, { [arg]: blank }), omitted, `${prompt}.${arg} ${JSON.stringify(blank)}`);
    }
    assert.match(await promptText(prompt, { [arg]: "given-value" }), /given-value/, `${prompt}.${arg}`);
  }
});
