import type { AddressRun } from "@ardia/core/src/address.ts";
import { Text, type StyleProp, type TextStyle } from "react-native";

export function AddressRunsText({ runs, ink, faded, style, testID, ellipsizeMode, maxFontSizeMultiplier }: { runs: readonly AddressRun[]; ink: string; faded: string; style: StyleProp<TextStyle>; testID?: string; ellipsizeMode?: "head" | "middle" | "tail" | "clip"; maxFontSizeMultiplier?: number }) {
  return (
    <Text testID={testID} numberOfLines={1} ellipsizeMode={ellipsizeMode} maxFontSizeMultiplier={maxFontSizeMultiplier} style={[style, { color: faded }]}>
      {runs.map((run, at) => (
        <Text key={at} testID={testID && run.strong ? `${testID}Host` : undefined} style={run.strong ? { color: ink } : null}>
          {run.text}
        </Text>
      ))}
    </Text>
  );
}
