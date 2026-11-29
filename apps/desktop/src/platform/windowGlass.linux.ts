import { ardiaHost, hostSupports } from "../host";
import type { BackdropThemeSource } from "../backdropTheme";
import { GLASS_BEHIND_WINDOW, GLASS_MODULE } from "../glassRegions";

const listeners = new Set<() => void>();
let active = !!ardiaHost && hostSupports(GLASS_BEHIND_WINDOW, ardiaHost) && ardiaHost.bootstrap.glassBehindWindow === true;
let listening = false;

function listen() {
  if (listening || !ardiaHost) return;
  listening = true;
  ardiaHost.onEvent((module, event, payload) => {
    if (module !== GLASS_MODULE || event !== "behindWindow" || !payload || typeof payload !== "object") return;
    const value = (payload as { value?: unknown }).value;
    if (typeof value !== "boolean" || value === active) return;
    active = value;
    for (const listener of listeners) listener();
  });
}

export const behindWindowGlassAvailable = (): boolean => {
  listen();
  return active;
};

export const watchBehindWindowGlassAvailability = (listener: () => void): (() => void) => {
  listen();
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const nativeWindowBackdrop = (): boolean => false;

export const refreshBehindWindowGlass = (): void => {};

export const watchBehindWindowGlass = (_element: HTMLElement, _theme: BackdropThemeSource | null = null): (() => void) => () => {};
