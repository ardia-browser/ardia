import { PLATFORM_IDS } from "../../lib/platformTerms";
import { confirm } from "../../state/app/system";
import { closeSettingsSheet, showSettingsSheet, useSettingsSheet } from "../../state/settings/sheet";
import { Button, Dialog, DialogActions, DialogTitle } from "../ui";

export const confirmInSettings: typeof confirm = (options) => {
  if (PLATFORM_IDS.otel !== "windows") return confirm(options);
  return new Promise((resolve) => {
    let active = true;
    const settle = (confirmed: boolean) => {
      if (!active) return false;
      active = false;
      unsubscribe();
      resolve({ confirmed, suppressed: false });
      return true;
    };
    const answer = (confirmed: boolean) => {
      if (settle(confirmed)) closeSettingsSheet();
    };
    const cancel = () => answer(false);
    const sheet = (
      <Dialog width="m" onDismiss={cancel} onSubmit={options.destructive ? cancel : () => answer(true)}>
        <DialogTitle subtitle={options.message}>{options.title}</DialogTitle>
        <DialogActions>
          <Button title={options.cancelTitle ?? "Cancel"} onPress={cancel} />
          <Button title={options.confirmTitle ?? "OK"} kind={options.destructive ? "destructive" : undefined} onPress={() => answer(true)} />
        </DialogActions>
      </Dialog>
    );
    const unsubscribe = useSettingsSheet.subscribe(({ sheet: current }) => {
      if (current !== sheet) settle(false);
    });
    showSettingsSheet(sheet);
  });
};
