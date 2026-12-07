import { PlatformColor } from "react-native";
import { Button, Form, HStack, Image, Label, LabeledContent, Section, Spacer, Stepper, Toggle } from "@expo/ui/swift-ui";
import { accessibilityHidden, accessibilityLabel, accessibilityValue, buttonStyle, disabled, font, foregroundStyle, labelsHidden, monospacedDigit, navigationBarTitleDisplayMode, navigationTitle, tint } from "@expo/ui/swift-ui/modifiers";
import { PERMISSION_NAMES, sortedPermissions, type PermissionKind } from "../../lib/sitePermissionNames";
import { siteOrigin } from "../../lib/siteOrigin";
import { openAllSiteSettings, resetZoom, setDesktopSite, setNightShadeOn, zoomToStep } from "../../state/page/actions";
import { revokeSiteAccess, useSitePermissions } from "../../state/settings/sitePermissions";
import { useTab } from "../../state/tabs/hooks";
import { THIS_SITE_FALLBACK, useThisSite } from "../settings/ThisSite";
import { modifierList, settingsSwitchStyle } from "../ui";
import type { SFSymbolName } from "../ui/sfSymbolNames";
import { useHeldSwitch } from "./heldSwitch";

const PRIMARY = { type: "hierarchical", style: "primary" } as const;
const SECONDARY = { type: "hierarchical", style: "secondary" } as const;
const TERTIARY = { type: "hierarchical", style: "tertiary" } as const;
const PERMISSION_SYMBOLS: Record<PermissionKind, SFSymbolName> = { camera: "camera", microphone: "mic", location: "location" };

const switchModifiers = (enabled = true) => modifierList(settingsSwitchStyle(), disabled(!enabled));

function RowLabel({ title, systemImage }: { title: string; systemImage: SFSymbolName }) {
  return <Label title={title} systemImage={systemImage} modifiers={[foregroundStyle(PRIMARY)]} />;
}

function SiteSwitch({ title, systemImage, value, enabled = true, onChange }: { title: string; systemImage: SFSymbolName; value: boolean; enabled?: boolean; onChange: (on: boolean) => void }) {
  const [shown, change] = useHeldSwitch(value, onChange);
  return (
    <Toggle isOn={shown} onIsOnChange={change} modifiers={switchModifiers(enabled)}>
      <RowLabel title={title} systemImage={systemImage} />
    </Toggle>
  );
}

function ZoomRow({ percent, step, steps, enabled }: { percent: string; step: number; steps: number; enabled: boolean }) {
  return (
    <HStack spacing={12}>
      <RowLabel title="Page Zoom" systemImage="textformat.size" />
      <Spacer />
      <Button label={percent} onPress={resetZoom} modifiers={[buttonStyle("borderless"), monospacedDigit(), foregroundStyle(SECONDARY), disabled(!enabled), accessibilityLabel("Reset Zoom"), accessibilityValue(percent)]} />
      <Stepper label="Page Zoom" value={step} min={0} max={Math.max(0, steps - 1)} step={1} onValueChange={zoomToStep} modifiers={[labelsHidden(), disabled(!enabled), accessibilityValue(percent)]} />
    </HStack>
  );
}

function SitePermissions({ origin }: { origin: string }) {
  const grant = useSitePermissions((s) => s.grants.find((one) => siteOrigin(one.origin) === origin));
  const kinds = grant ? sortedPermissions(grant.permissions) : [];
  if (!grant || !kinds.length) return null;
  return (
    <Section title="Permissions">
      {kinds.map((kind) => (
        <Toggle key={kind} isOn onIsOnChange={(on) => (on ? undefined : void revokeSiteAccess(grant.origin, kind))} modifiers={switchModifiers()}>
          <RowLabel title={PERMISSION_NAMES[kind]} systemImage={PERMISSION_SYMBOLS[kind]} />
        </Toggle>
      ))}
    </Section>
  );
}

export function SystemSitePage() {
  const site = useThisSite({ whileClosed: true });
  const isPrivate = useTab(site?.tabId ?? "")?.isPrivate ?? false;
  const model = site?.model;
  return (
    <Form modifiers={modifierList(navigationTitle(site?.host ?? THIS_SITE_FALLBACK), navigationBarTitleDisplayMode("inline"), tint(PlatformColor("systemBlue")))}>
      {model ? (
        <Section>
          <SiteSwitch title="Night Shade" systemImage={model.nightShadeOn ? "moon.fill" : "moon"} value={model.nightShadeOn} enabled={model.siteSwitches} onChange={setNightShadeOn} />
          <ZoomRow percent={model.zoomPercent} step={model.zoomStep} steps={model.zoomSteps} enabled={model.isWebPage} />
          <SiteSwitch title="Desktop Site" systemImage="desktopcomputer" value={model.desktopSite} enabled={model.isWebPage} onChange={setDesktopSite} />
        </Section>
      ) : null}
      {site?.origin && !isPrivate ? <SitePermissions origin={site.origin} /> : null}
      <Section>
        <Button onPress={openAllSiteSettings} modifiers={[tint("primary")]}>
          <LabeledContent label={<RowLabel title="All Site Settings" systemImage="gearshape" />}>
            <Image systemName="chevron.right" size={13} modifiers={[foregroundStyle(TERTIARY), font({ weight: "semibold" }), accessibilityHidden(true)]} />
          </LabeledContent>
        </Button>
      </Section>
    </Form>
  );
}
