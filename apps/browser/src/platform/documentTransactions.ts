import { documentSaved, readDocument, writeDocument } from "./documents";

export type DocumentChange = (stored: string | null) => string | null;

type CachedDocuments = {
  read(name: string): string | null;
  write(name: string, contents: string): void;
  saved(name: string): Promise<void>;
};

export function createCachedDocumentTransactions(documents: CachedDocuments) {
  return (name: string, change: DocumentChange): Promise<string | null> => {
    try {
      const stored = documents.read(name) ?? null;
      const next = change(stored);
      if (next === null) return Promise.resolve(stored);
      documents.write(name, next);
      return documents.saved(name).then(() => next);
    } catch (error) {
      return Promise.reject(error);
    }
  };
}

export const updateDocument = createCachedDocumentTransactions({
  read: (name) => readDocument(name),
  write: (name, contents) => writeDocument(name, contents),
  saved: (name) => documentSaved(name),
});

export const watchDocumentCommits = (_name: string, _adopt: (stored: string | null) => void) => () => {};
