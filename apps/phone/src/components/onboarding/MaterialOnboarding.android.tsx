import { Button, Column, Host, ListItem, Switch, Text, TextButton } from "@expo/ui/jetpack-compose";
import { clip, defaultMinSize, fillMaxWidth, Shapes, testID, toggleable } from "@expo/ui/jetpack-compose/modifiers";
import type { ReactNode } from "react";
import { useMaterialTheme } from "../ui/materialTheme";
import { MATERIAL_SEGMENT_GAP, materialSegmentCorners } from "../ui/materialTokens";
import { actionLayout } from "../ui/tokens";
import type { MaterialOnboardingActionProps, MaterialOnboardingListProps } from "./MaterialOnboarding";

function MaterialHost({ children }: { children: ReactNode }) {
  const { dark, scheme } = useMaterialTheme();
  return (
    <Host matchContents={{ vertical: true }} colorScheme={dark ? "dark" : "light"} colorOverrides={scheme as Record<keyof typeof scheme, `#${string}`>} ignoreSafeAreaKeyboardInsets>
      {children}
    </Host>
  );
}

export function MaterialOnboardingAction({ title, onPress, secondary }: MaterialOnboardingActionProps) {
  const Action = secondary ? TextButton : Button;
  return (
    <MaterialHost>
      <Action
        onClick={onPress}
        modifiers={[
          fillMaxWidth(),
          defaultMinSize({ minHeight: secondary ? actionLayout.height.regular : actionLayout.height.hero }),
          testID(secondary ? "materialOnboardingSecondary" : "materialOnboardingPrimary"),
        ]}
      >
        <Text style={{ typography: secondary ? "labelLarge" : "titleMedium", textAlign: "center" }}>{title}</Text>
      </Action>
    </MaterialHost>
  );
}

export function MaterialOnboardingList({ rows }: MaterialOnboardingListProps) {
  const { scheme } = useMaterialTheme();
  return (
    <MaterialHost>
      <Column modifiers={[fillMaxWidth()]} verticalArrangement={{ spacedBy: MATERIAL_SEGMENT_GAP }}>
        {rows.map(({ title, toggle }, index) => {
          const corners = materialSegmentCorners(index, rows.length);
          const shape = Shapes.RoundedCorner({
            topStart: corners.borderTopLeftRadius,
            topEnd: corners.borderTopRightRadius,
            bottomStart: corners.borderBottomLeftRadius,
            bottomEnd: corners.borderBottomRightRadius,
          });
          return (
            <ListItem
              key={title}
              colors={{ containerColor: scheme.surfaceContainerHigh }}
              modifiers={[
                clip(shape),
                ...(toggle ? [toggleable(toggle.checked, () => toggle.onChange(!toggle.checked), { role: "switch" })] : []),
              ]}
            >
              <ListItem.HeadlineContent>
                <Text>{title}</Text>
              </ListItem.HeadlineContent>
              {toggle ? (
                <ListItem.TrailingContent>
                  <Switch value={toggle.checked} />
                </ListItem.TrailingContent>
              ) : null}
            </ListItem>
          );
        })}
      </Column>
    </MaterialHost>
  );
}

export function MaterialDefaultBrowserInstructions({ steps }: { steps: readonly string[] }) {
  return <MaterialOnboardingList rows={steps.map((title, index) => ({ title: `${index + 1}. ${title}` }))} />;
}
