import type { ParkedPins } from "../browser/types";

export function collapsedPinGroups(parked: Record<string, ParkedPins>): Record<string, ParkedPins> {
  return Object.fromEntries(
    Object.entries(parked).map(([profileId, pins]) => [profileId, { ...pins, groups: pins.groups.map((group) => ({ ...group, collapsed: true })) }]),
  );
}
