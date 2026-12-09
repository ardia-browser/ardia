import { failureOf, parseEvent, type Provider } from "./providers.ts";
import { SseReader } from "./sse.ts";

export type Pending = {
  id: number | null;
  reader: SseReader;
  text: string;
  problem: string | null;
  status: number;
  errorBody: string;
  refused: boolean;
  provider: Provider;
  stopped: boolean;
};

export type Outcome = { text: string; error: boolean };

const MAX_ERROR_BODY = 65536;

export function start(provider: Provider): Pending {
  return {
    id: null,
    reader: new SseReader(),
    text: "",
    problem: null,
    status: 0,
    errorBody: "",
    refused: false,
    provider,
    stopped: false,
  };
}

export function take(run: Pending, payload: string): void {
  const event = parseEvent(run.provider, payload);
  if (!event) return;
  if (event.kind === "text") run.text += event.text;
  else if (event.kind === "error") run.problem = event.text;
}

export function chunk(run: Pending, data: string): void {
  if (run.refused) {
    if (run.errorBody.length < MAX_ERROR_BODY) run.errorBody += data;
    return;
  }
  for (const payload of run.reader.push(data)) take(run, payload);
}

export function end(run: Pending, error: string | null): Outcome {
  if (run.refused) {
    return { text: failureOf(run.status, run.errorBody), error: true };
  }
  for (const payload of run.reader.finish()) take(run, payload);
  const problem = error || run.problem;
  if (problem) return { text: problem, error: true };
  return { text: run.text, error: false };
}
