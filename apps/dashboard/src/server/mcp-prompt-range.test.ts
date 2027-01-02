import assert from "node:assert/strict";
import { test } from "node:test";
import { handleMcpRequest } from "./mcp-server.ts";

async function retentionPrompt(args: Record<string, unknown>): Promise<string> {
  const body = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "prompts/get", params: { name: "find_retention_drivers", arguments: args } });
  const request = new Request("https://dash.ardia.dev/mcp", { method: "POST", headers: { "Content-Type": "application/json" }, body });
  const response = await handleMcpRequest(request, async () => ({ ok: true, email: "admin@ardia.dev", method: "token" }));
  return (await response.json()).result.messages[0].content.text;
}

test("the retention prompt asks for 30 days when the range is left blank", async () => {
  assert.match(await retentionPrompt({ range: "" }), /range="30d"/);
  assert.match(await retentionPrompt({}), /range="30d"/);
  assert.match(await retentionPrompt({ range: "90d" }), /range="90d"/);
});
