import type { DocumentChange } from "../../browser/src/platform/documentTransactions";

export const DOCUMENT_LOCK_PREFIX = "ardia-document:";
export const DOCUMENT_COMMITS_CHANNEL = "ardia-document-commits";

type DocumentLocks = { request<T>(name: string, options: { mode: "exclusive" | "shared" }, work: () => Promise<T>): Promise<T> };
type CommitMessage = { data: unknown };
type CommitChannel = {
  postMessage(message: { name: string }): void;
  addEventListener(type: "message", listener: (event: CommitMessage) => void): void;
  removeEventListener(type: "message", listener: (event: CommitMessage) => void): void;
};

export type HostDocumentTransactionDeps = {
  locks: DocumentLocks | undefined;
  channel: CommitChannel | undefined;
  refresh(name: string): Promise<boolean>;
  read(name: string): string | null;
  save(name: string, contents: string): Promise<void>;
};

const committedName = (event: CommitMessage) => {
  const data = event.data;
  return data && typeof data === "object" && "name" in data && typeof data.name === "string" ? data.name : null;
};

export function createHostDocumentTransactions(deps: HostDocumentTransactionDeps) {
  const running = new Set<Promise<unknown>>();
  const paused = new Set<string>();
  const reloaders = new Set<() => void>();
  let generation = 0;
  const locked = <T>(name: string, mode: "exclusive" | "shared", work: () => Promise<T>): Promise<T> => {
    if (deps.locks) return deps.locks.request(`${DOCUMENT_LOCK_PREFIX}${name}`, { mode }, work);
    return Promise.reject(new Error("Document transactions require Web Locks"));
  };
  const readStored = async (name: string) => {
    await deps.refresh(name);
    return deps.read(name);
  };
  const track = <T>(run: Promise<T>) => {
    running.add(run);
    const done = () => void running.delete(run);
    run.then(done, done);
    return run;
  };
  const update = (name: string, change: DocumentChange): Promise<string | null> => {
    if (paused.size) return Promise.reject(new Error("Document transactions are quiesced"));
    return track(locked(name, "exclusive", async () => {
      const stored = await readStored(name);
      const next = change(stored);
      if (next === null) return stored;
      await deps.save(name, next);
      try {
        deps.channel?.postMessage({ name });
      } catch {}
      return next;
    }));
  };
  const watch = (name: string, adopt: (stored: string | null) => void) => {
    let watching = true;
    const reload = () => {
      if (!watching || paused.size) return;
      const started = generation;
      void locked(name, "shared", async () => {
        if (!watching || paused.size || started !== generation) return;
        const stored = await readStored(name);
        if (watching && !paused.size && started === generation) adopt(stored);
      }).catch(() => {});
    };
    const listener = (event: CommitMessage) => {
      if (committedName(event) === name) reload();
    };
    deps.channel?.addEventListener("message", listener);
    reloaders.add(reload);
    reload();
    return () => {
      watching = false;
      reloaders.delete(reload);
      deps.channel?.removeEventListener("message", listener);
    };
  };
  const quiesce = (token: string) => {
    paused.add(token);
    generation++;
  };
  const resume = (token: string) => {
    if (!paused.delete(token) || paused.size) return;
    for (const reload of reloaders) reload();
  };
  const flush = async () => {
    while (running.size) await Promise.allSettled([...running]);
    return 0;
  };
  return { update, watch, quiesce, resume, flush };
}
