export const CONTAINER_TAB_INDICATORS = ["dots", "tint", "lines", "halo", "pigment", "glossy"] as const;
export type ContainerTabIndicator = (typeof CONTAINER_TAB_INDICATORS)[number];

export function containerTabIndicatorKind(containerTabIndicator: ContainerTabIndicator) {
  switch (containerTabIndicator) {
    case "dots": return "dots";
    case "lines": return "lines";
    case "halo": return "halo";
    case "tint": return "tint";
    case "pigment": return "pigment";
    case "glossy": return "glossy";
  }
}
