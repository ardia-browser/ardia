export type OmarchyMarker = "missing" | "regular" | "other";

export const omarchyGlassyActive = (glassy: OmarchyMarker, opaque: OmarchyMarker): boolean => glassy === "regular" && opaque === "missing";

export const omarchyGlassBehindWindow = (omarchy: boolean, wayland: boolean, glassy: OmarchyMarker, opaque: OmarchyMarker): boolean =>
  omarchy && wayland && omarchyGlassyActive(glassy, opaque);
