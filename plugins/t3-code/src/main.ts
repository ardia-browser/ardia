import { command } from "ardia/chrome";
import { appStore } from "./host.ts";

const store = appStore();

command.on((event: { command: string }) => {
  if (event.command === "t3-code.new") void store.newThread();
  else if (event.command === "t3-code.sync") store.syncNow();
  else if (event.command === "t3-code.panel") store.setPanel(!store.panel);
});
