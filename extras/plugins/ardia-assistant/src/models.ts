import { fetch } from "ardia/net";

import {
  effectiveEndpoint,
  endpointProblem,
  failureOf,
  modelNames,
  modelsUrl,
  type Provider,
} from "./providers.ts";

export async function listModels(
  provider: Provider,
  endpoint: string,
  key: string,
): Promise<string[]> {
  const problem = endpointProblem(provider, endpoint, key);
  if (problem) throw new Error(problem);
  const headers: Record<string, string> = {};
  if (provider.id === "anthropic") {
    if (key) headers["x-api-key"] = key;
    headers["anthropic-version"] = "2023-06-01";
  } else if (key) {
    headers.authorization = `Bearer ${key}`;
  }
  const reply = await fetch(modelsUrl(effectiveEndpoint(provider, endpoint)), {
    method: "GET",
    headers,
    timeoutMs: 30000,
  });
  if (reply.status < 200 || reply.status >= 300) {
    throw new Error(failureOf(reply.status, reply.body ?? ""));
  }
  return modelNames(reply.body ?? "");
}
