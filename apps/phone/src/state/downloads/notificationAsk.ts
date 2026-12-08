export const NOTIFICATION_ASK_AFTER_MS = 8000;

export type NotificationAsk = {
  started: (id: string) => void;
  forget: () => void;
};

export function notificationAsk(
  stillRunning: (id: string) => boolean,
  inFront: () => boolean,
  ask: () => void,
  schedule: (run: () => void, ms: number) => () => void,
): NotificationAsk {
  let asked = false;
  const waiting = new Map<string, () => void>();
  return {
    started(id) {
      if (asked || waiting.has(id)) return;
      waiting.set(
        id,
        schedule(() => {
          waiting.delete(id);
          if (asked || !stillRunning(id) || !inFront()) return;
          asked = true;
          for (const cancel of waiting.values()) cancel();
          waiting.clear();
          ask();
        }, NOTIFICATION_ASK_AFTER_MS),
      );
    },
    forget() {
      for (const cancel of waiting.values()) cancel();
      waiting.clear();
      asked = false;
    },
  };
}
