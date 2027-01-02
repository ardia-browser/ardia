import type { ViewContext } from "ardia/ui";
import { Icon } from "ardia/widgets";
import { appStore } from "./host.ts";

export default function More(_props: {}, cx: ViewContext<{}>) {
  const store = appStore();
  const watching = cx.useRef(false);
  if (!watching.current) {
    watching.current = true;
    store.watch(() => cx.notify());
  }
  return (
    <div class="flex flex-row items-center gap-2 w-full h-9 px-3 rounded-lg cursor-pointer text-muted hover:bg-surface-hover" onClick={() => void store.more()}>
      <Icon name={store.loading ? "hourglass" : "chevron.down"} size={12} />
      <div class="text-sm truncate">{store.loading ? "Loading…" : `Show more (${store.remaining})`}</div>
    </div>
  );
}
