import { isSourceScope, scopeFromHint, scopedSearchUrl, type SearchEngine, type SearchScope, type Suggestion } from "@ardia/core";
import type { Disposition } from "../../state/omnibox/openFromBar";
import { noteOmniboxSourceScope } from "../../state/telemetry/usage";
import type { BarEvent } from "./barText";

export const countSourceScope = (dispatch: (e: BarEvent) => void) => (e: BarEvent) => {
  if (e.kind === "enteredScope" && isSourceScope(e.scope)) noteOmniboxSourceScope();
  dispatch(e);
};

export function enterSourceHint(s: Suggestion | undefined, scope: SearchScope | null, from: string, dispatch: (e: BarEvent) => void, plainTab = true): boolean {
  if (!plainTab || scope) return false;
  const hinted = s?.kind === "action" ? scopeFromHint(s.id) : null;
  if (!hinted) return false;
  dispatch({ kind: "enteredScope", scope: hinted, from: from || "@" });
  return true;
}

export function searchEmptySource(scope: SearchScope | null, text: string, engine: Pick<SearchEngine, "url">, disposition: Disposition, go: (url: string, disposition: Disposition) => void): boolean {
  if (!isSourceScope(scope)) return false;
  const query = text.trim();
  if (query) go(scopedSearchUrl(scope, query, engine), disposition);
  return true;
}
