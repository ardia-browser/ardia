import type { sync } from "../../platform/sync.ts";
import { dismissToast, showToast, useToastHost, useToasts } from "../toasts/store.ts";
import { couldNotSendToast, shareFailureDetail } from "./syncRules.ts";

type Notices = Pick<typeof sync, "nextShareFailure" | "acknowledgeShareFailure">;
type Notice = NonNullable<Awaited<ReturnType<Notices["nextShareFailure"]>>>;

export function watchShareFailures(notices: Notices, active: () => boolean) {
  let loading = false;
  let showing: { toastId: number; notice: Notice } | undefined;

  function canShow() {
    const { visible, settingsToken } = useToastHost.getState();
    return visible && settingsToken === null && active();
  }

  async function showNext() {
    if (loading || !canShow() || useToasts.getState().toast) return;
    loading = true;
    try {
      const notice = await notices.nextShareFailure();
      if (!notice || !canShow() || useToasts.getState().toast) return;
      const toastId = showToast({
        key: `share-failure-${notice.id}-${notice.reason}`,
        title: couldNotSendToast(notice.device),
        detail: shareFailureDetail(notice.reason),
        icon: "warning",
      });
      showing = { toastId, notice };
    } catch {} finally {
      loading = false;
    }
  }

  async function acknowledge(notice: Notice) {
    loading = true;
    try {
      await notices.acknowledgeShareFailure(notice);
    } catch {
      return;
    } finally {
      loading = false;
    }
    void showNext();
  }

  function refresh() {
    if (canShow()) {
      void showNext();
      return;
    }
    const previous = showing;
    showing = undefined;
    if (previous && useToasts.getState().toast?.id === previous.toastId) dismissToast();
  }

  const unsubscribeHost = useToastHost.subscribe(refresh);
  const unsubscribeToasts = useToasts.subscribe((state, before) => {
    if (state.toast?.id === before.toast?.id) return;
    const previous = showing;
    showing = undefined;
    if (state.toast || !canShow()) return;
    if (previous && previous.toastId === before.toast?.id) void acknowledge(previous.notice);
    else void showNext();
  });
  refresh();
  return {
    refresh,
    stop() {
      unsubscribeHost();
      unsubscribeToasts();
    },
  };
}
