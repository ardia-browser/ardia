import { registerDocumentProducer } from "./documentFlush";
import { createHostDocumentTransactions, DOCUMENT_COMMITS_CHANNEL } from "./hostDocumentTransactions";
import { readDocument, refreshDocument, saveDocument } from "./shims/shellBase";

export type { DocumentChange } from "../../browser/src/platform/documentTransactions";

const transactions = createHostDocumentTransactions({
  locks: typeof navigator === "undefined" ? undefined : navigator.locks,
  channel: typeof BroadcastChannel === "undefined" ? undefined : new BroadcastChannel(DOCUMENT_COMMITS_CHANNEL),
  refresh: (name) => refreshDocument(name),
  read: (name) => readDocument(name),
  save: (name, contents) => saveDocument(name, contents),
});

registerDocumentProducer(transactions);

export const updateDocument = transactions.update;
export const watchDocumentCommits = transactions.watch;
