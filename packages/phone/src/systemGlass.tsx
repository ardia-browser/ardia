import { requireNativeViewManager, requireOptionalNativeModule } from "expo-modules-core";
import { createElement, type ComponentType } from "react";
import { Platform, type ColorValue, type ViewProps } from "react-native";

export type SystemGlassProps = ViewProps & { incognito?: boolean; dark?: boolean; tint?: ColorValue; interactive?: boolean; backdrop?: boolean; radius?: number; squareBottom?: boolean; shown?: boolean; shownMs?: number };

const hasNative = Platform.OS === "ios" && requireOptionalNativeModule("ArdiaPhoneSystemGlass") !== null;

let glassView: ComponentType<SystemGlassProps> | undefined;
const glass = () => (glassView ??= requireNativeViewManager<SystemGlassProps>("ArdiaPhoneSystemGlass", "SystemGlass"));

export const systemGlassIsNative = () => hasNative;

export function SystemGlass(props: SystemGlassProps) {
  if (!hasNative) return null;
  return createElement(glass(), { pointerEvents: props.interactive ? "auto" : "none", ...props });
}
