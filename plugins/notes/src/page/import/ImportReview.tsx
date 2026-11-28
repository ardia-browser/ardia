import { useState, useSyncExternalStore } from "react";
import type * as Y from "yjs";
import { listReview, reviewOf, type ReviewChoice, type ReviewItem } from "../../shared/importReview";
import { useApp } from "../app/context";
import { toast } from "../ui/toast";
import "./import.css";

const versions = new WeakMap<Y.Doc, { version: number; listeners: Set<() => void> }>();

function signalOf(tree: Y.Doc) {
  let signal = versions.get(tree);
  if (!signal) {
    const made = { version: 0, listeners: new Set<() => void>() };
    signal = made;
    versions.set(tree, made);
    reviewOf(tree).observeDeep(() => {
      made.version++;
      for (const listener of [...made.listeners]) listener();
    });
  }
  return signal;
}

export function useReview(tree: Y.Doc | null | undefined): ReviewItem[] {
  useSyncExternalStore(
    (listener) => {
      if (!tree) return () => {};
      const signal = signalOf(tree);
      signal.listeners.add(listener);
      return () => signal.listeners.delete(listener);
    },
    () => (tree ? signalOf(tree).version : -1),
  );
  return tree ? listReview(tree) : [];
}

const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

export const reviewLine = (conflicts: number, removed: number) =>
  [conflicts ? `${plural(conflicts, "page")} changed in both Notion and Notes` : "", removed ? `${plural(removed, "page")} removed in Notion` : ""].filter(Boolean).join(" · ");

function useResolve(workspace: string) {
  const app = useApp();
  const [busy, setBusy] = useState(false);
  const resolve = async (items: { id: string; choice: ReviewChoice; version?: string }[]) => {
    if (!items.length || busy) return;
    setBusy(true);
    try {
      await app.client.call("importResolve", { workspace, items });
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };
  return { busy, resolve };
}

const CONFLICT_CHOICES: { choice: ReviewChoice; label: string }[] = [
  { choice: "mine", label: "Keep mine" },
  { choice: "notion", label: "Use Notion’s" },
  { choice: "both", label: "Keep both" },
];

const REMOVED_CHOICES: { choice: ReviewChoice; label: string }[] = [
  { choice: "keep", label: "Keep" },
  { choice: "trash", label: "Move to Trash" },
];

const choicesFor = (item: ReviewItem) => (item.kind === "removed" ? REMOVED_CHOICES : CONFLICT_CHOICES);

const describe = (item: ReviewItem) => (item.kind === "removed" ? "Removed in Notion" : item.kind === "column" ? "Column changed in both Notion and Notes" : "Changed in both Notion and Notes");

export function ImportReviewList({ workspace, onDone }: { workspace: string; onDone?: () => void }) {
  const app = useApp();
  const items = useReview(app.trees.get(workspace));
  const { busy, resolve } = useResolve(workspace);
  const conflicts = items.filter((i) => i.kind !== "removed");
  const removed = items.filter((i) => i.kind === "removed");
  if (!items.length)
    return (
      <div className="n-imp-review" data-testid="import-review">
        <p className="n-imp-detail-hint" data-testid="import-review-empty">
          Nothing left to review.
        </p>
        {onDone ? (
          <button type="button" className="n-ob-link" onClick={onDone}>
            Close
          </button>
        ) : null}
      </div>
    );
  const group = (label: string, list: ReviewItem[], all: { choice: ReviewChoice; label: string }[]) =>
    list.length ? (
      <section className="n-imp-review-group">
        <div className="n-imp-review-head">
          <span className="n-ob-eyebrow">{label}</span>
          <span className="n-imp-review-all">
            {all.map((c) => (
              <button key={c.choice} type="button" className="n-ob-link" disabled={busy} data-testid={`import-review-all-${c.choice}`} onClick={() => void resolve(list.map((i) => ({ id: i.id, choice: c.choice, version: i.version })))}>
                {c.label} for all
              </button>
            ))}
          </span>
        </div>
        <ul className="n-imp-review-items">
          {list.map((item) => (
            <li key={item.id} className="n-imp-review-item" data-testid="import-review-item" data-kind={item.kind}>
              <span className="n-imp-review-title">{item.title || "Untitled"}</span>
              <span className="n-imp-review-actions">
                {choicesFor(item).map((c) => (
                  <button key={c.choice} type="button" className="n-button" disabled={busy} data-testid={`import-review-${c.choice}`} onClick={() => void resolve([{ id: item.id, choice: c.choice, version: item.version }])}>
                    {c.label}
                  </button>
                ))}
              </span>
            </li>
          ))}
        </ul>
      </section>
    ) : null;
  return (
    <div className="n-imp-review" data-testid="import-review">
      {group("Changed in both Notion and Notes", conflicts, CONFLICT_CHOICES)}
      {group("Removed in Notion", removed, REMOVED_CHOICES)}
    </div>
  );
}

export function ImportConflictBanner({ workspace, page }: { workspace: string; page: string }) {
  const app = useApp();
  const items = useReview(app.trees.get(workspace)).filter((i) => i.page === page && i.kind !== "column");
  const { busy, resolve } = useResolve(workspace);
  const item = items[0];
  if (!item) return null;
  return (
    <div className="n-imp-banner" role="status" data-testid="import-banner" data-kind={item.kind}>
      <span className="n-imp-banner-text">{item.kind === "removed" ? "This page was removed in Notion." : "This page changed in both Notion and Notes."}</span>
      <span className="n-imp-banner-actions">
        {choicesFor(item).map((c) => (
          <button key={c.choice} type="button" className="n-button" disabled={busy} data-testid={`import-banner-${c.choice}`} onClick={() => void resolve([{ id: item.id, choice: c.choice, version: item.version }])}>
            {c.label}
          </button>
        ))}
      </span>
      <span className="n-muted n-imp-banner-note">{describe(item)}</span>
    </div>
  );
}
