import { controlSize, shape, space, stroke, type ColorRoles } from "../ui";

export const pageMenuInkFrom = (roles: Pick<ColorRoles, "groupedBackground" | "groupedCell" | "rowPressed" | "separator">) => ({
  solid: roles.groupedBackground,
  cell: roles.groupedCell,
  rowPressed: roles.rowPressed,
  separator: roles.separator,
});

export const pageMenuCards = {
  padding: space.m,
  sectionGap: space.m,
  groupRadius: shape.card,
  navigationRadius: shape.card,
  barHeight: 46,
  barButton: controlSize.hitTarget,
  barGlyph: 19,
  tileRadius: 18,
  tileGap: space.m,
  tileGlyph: 32,
  tileLabelGap: 6,
  captionLines: 2,
  feedbackLines: 2,
  addressLines: 6,
  addressLinesBelow: 10,
  dockedAddressLines: 2,
  captionAdvance: 0.55,
  largeTextTileHeight: 64,
  rowHeight: 52,
  rowGlyph: 22,
  iconSlot: 30,
  rowInset: space.l,
  iconGap: 14,
  divider: stroke.hairline,
  sendChevron: 14,
  sendMenuWidth: 250,
} as const;

export const classicPageMenu = { rowGlyph: 20, zoomGlyph: 16 } as const;
