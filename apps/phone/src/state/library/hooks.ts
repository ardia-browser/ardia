import { useEffect, useState } from "react";
import { ARCHIVE_SEARCH_DELAY_MS } from "../../lib/archiveDay";
import { useSync } from "../sync/store";
import { shownProfile } from "../sync/syncRules";
import { useTabs } from "../tabs/store";
import { loadHistory, useLibrary } from "./store";

function useSettledQuery(query: string) {
  const [settled, setSettled] = useState("");
  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      setSettled("");
      return;
    }
    const wait = setTimeout(() => setSettled(trimmed), ARCHIVE_SEARCH_DELAY_MS);
    return () => clearTimeout(wait);
  }, [query]);
  return settled;
}

export function useHistoryList(query: string) {
  const open = useLibrary((s) => s.open);
  const entries = useLibrary((s) => s.history);
  const loaded = useLibrary((s) => s.historyLoaded);
  const shownQuery = useLibrary((s) => s.historyQuery);
  const complete = useLibrary((s) => s.historyComplete);
  const space = useTabs((s) => s.spaces.current);
  const synced = useSync((s) => shownProfile(s.view, s.status)?.history ?? null);
  const settled = useSettledQuery(query);
  useEffect(() => {
    if (open) void loadHistory(settled);
  }, [open, space, synced, settled]);
  return { entries, loaded, complete, query: shownQuery };
}
