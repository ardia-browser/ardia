import type { ViewContext } from "ardia/ui";
import { Icon } from "ardia/widgets";
import { appStore } from "./host.ts";

export default function Button(_props: {}, cx: ViewContext<{}>) {
  const store = appStore();
  const watching = cx.useRef(false);
  if (!watching.current) {
    watching.current = true;
    store.watch(() => cx.notify());
  }
  return (
    <div class={`flex items-center justify-center size-7 rounded-lg cursor-pointer hover:bg-surface-hover ${store.panel ? "bg-selected" : ""}`} onClick={() => store.setPanel(!store.panel)}>
      <Icon name="terminal" size={15} />
    </div>
  );
}
