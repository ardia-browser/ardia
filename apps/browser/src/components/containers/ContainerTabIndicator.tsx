import { View } from "react-native";
import { mix } from "../../lib/color";
import type { ContainerTabIndicator as IndicatorMode } from "../../state/settings/containerTabAppearance";
import { containerDotLayout } from "../sidebar/engineMarkLayout";
import {
  CONTAINER_INDICATOR_GLOSSY_GLINT,
  CONTAINER_INDICATOR_GLOSSY_RIM,
  CONTAINER_INDICATOR_HIGHLIGHT_COLOR,
  CONTAINER_INDICATOR_PIGMENT_GLINT,
  CONTAINER_INDICATOR_SCALE,
} from "./tokens";

export function ContainerTabIndicator({ color, cutoutColor, size, mode = "dots" }: {
  color: string;
  cutoutColor: string;
  size: number;
  mode?: IndicatorMode;
}) {
  const { diameter, right, bottom } = containerDotLayout(size);
  const factor = diameter / CONTAINER_INDICATOR_SCALE;
  const coreSize = 7 * factor;
  const innerSize = 9 * factor;
  const dot = color;
  const halo = mix(dot, CONTAINER_INDICATOR_HIGHLIGHT_COLOR, 0.08);
  const dotStyle = [DOT, { width: coreSize, height: coreSize, borderRadius: coreSize / 2, backgroundColor: dot }];
  return (
    <View pointerEvents="none" accessible={false} style={[CUTOUT, { width: diameter, height: diameter, borderRadius: diameter / 2, right, bottom, backgroundColor: cutoutColor }]}>
      {mode === "halo" ? (
        <>
          <View style={[OUTER_HALO, { width: diameter, height: diameter, borderRadius: diameter / 2, backgroundColor: halo }]} />
          <View style={[INNER_HALO, { width: innerSize, height: innerSize, borderRadius: innerSize / 2, backgroundColor: halo }]} />
          <View style={[DOT, { width: coreSize, height: coreSize, borderRadius: coreSize / 2, backgroundColor: color }]} />
        </>
      ) : null}
      {mode === "pigment" ? (
        <>
          <View style={[PIGMENT_RIM, { width: innerSize, height: innerSize, borderRadius: innerSize / 2, backgroundColor: mix(color, CONTAINER_INDICATOR_HIGHLIGHT_COLOR, 0.22) }]} />
          <View style={dotStyle} />
          <View style={[PIGMENT_GLINT, { width: CONTAINER_INDICATOR_PIGMENT_GLINT.size * factor, height: CONTAINER_INDICATOR_PIGMENT_GLINT.size * factor, left: CONTAINER_INDICATOR_PIGMENT_GLINT.offset * factor, top: CONTAINER_INDICATOR_PIGMENT_GLINT.offset * factor, borderRadius: factor }]} />
        </>
      ) : null}
      {mode === "glossy" ? (
        <>
          <View style={[dotStyle, GLOSSY_RIM, { backgroundColor: color, borderWidth: CONTAINER_INDICATOR_GLOSSY_RIM.width * factor }]} />
          <View style={[GLOSSY_GLINT, { width: CONTAINER_INDICATOR_GLOSSY_GLINT.width * factor, height: CONTAINER_INDICATOR_GLOSSY_GLINT.height * factor, top: CONTAINER_INDICATOR_GLOSSY_GLINT.offset * factor, left: CONTAINER_INDICATOR_GLOSSY_GLINT.offset * factor, borderRadius: CONTAINER_INDICATOR_GLOSSY_GLINT.radius * factor }]} />
        </>
      ) : null}
      {["dots", "tint"].includes(mode) ? <View style={dotStyle} /> : null}
    </View>
  );
}

const CUTOUT = {
  position: "absolute" as const,
  alignItems: "center" as const,
  justifyContent: "center" as const,
};
const DOT = {};
const OUTER_HALO = { position: "absolute" as const, opacity: 0.12 };
const INNER_HALO = { position: "absolute" as const, opacity: 0.28 };
const PIGMENT_RIM = { position: "absolute" as const, opacity: 0.6 };
const PIGMENT_GLINT = { position: "absolute" as const, backgroundColor: CONTAINER_INDICATOR_PIGMENT_GLINT.color };
const GLOSSY_RIM = { borderColor: CONTAINER_INDICATOR_GLOSSY_RIM.color };
const GLOSSY_GLINT = { position: "absolute" as const, backgroundColor: CONTAINER_INDICATOR_GLOSSY_GLINT.color, transform: [{ rotate: CONTAINER_INDICATOR_GLOSSY_GLINT.rotation }] };
