import { useContext, useState } from "react";
import { PlatformColor, View } from "react-native";
import { Button, ConfirmationDialog, Form, HStack, Image, LabeledContent, NavigationLink, Picker, RNHostView, Section, SwipeActions, Text, Toggle, VStack } from "@expo/ui/swift-ui";
import { accessibilityElement, accessibilityHidden, accessibilityHint, font, foregroundStyle, frame, navigationBarTitleDisplayMode, navigationTitle, pickerStyle, tag, tint } from "@expo/ui/swift-ui/modifiers";
import { bottomBarCollapses } from "../../lib/barCollapse";
import { permissionSummary, PERMISSION_NAMES, sortedPermissions } from "../../lib/sitePermissionNames";
import { setBlockingCategory, setCollapsesBottomBar, setDefaultNightShade, setSwipeNavigation, useBlocking, useEngines } from "../../state/settings/actions";
import { usePreferences } from "../../state/settings/hooks";
import { settingsRouteKey, type SettingsRoute } from "../../state/settings/nav";
import { formatNumber } from "../../state/settings/settingsRules";
import { refreshSitePermissions, revokeSiteAccess, useSitePermissions } from "../../state/settings/sitePermissions";
import type { SitePermissionGrant } from "../../platform/pages";
import { contentMargins, Favicon, modifierList, neverBounces, settingsChrome, settingsLayout, settingsSwitchStyle, useDesign } from "../ui";
import { ExpoRowText } from "./ExpoRowLabel";
import { everySiteTitles, NIGHT_SHADE, SWIPE_NAVIGATION } from "./SitePages";
import { SettingsPageOpenedContext, useWhenOpened } from "./settingsOpened";

const SECONDARY = { type: "hierarchical", style: "secondary" } as const;
const TERTIARY = { type: "hierarchical", style: "tertiary" } as const;
const FILL = Number.MAX_SAFE_INTEGER;

export function ExpoSiteSettingsPage() {
  const opened = useContext(SettingsPageOpenedContext);
  return (
    <Form modifiers={modifierList(navigationTitle("Site settings"), navigationBarTitleDisplayMode("inline"), tint(PlatformColor("systemBlue")), settingsChrome(), neverBounces(), contentMargins({ edges: "top", length: settingsLayout.expoListTop }))}>
      <ExpoSiteSettingsSections />
      {opened ? <AllowedSites /> : null}
    </Form>
  );
}

export function ExpoSiteSettingsSections({ openRoute, besideSite = false }: { openRoute?: (route: SettingsRoute) => void; besideSite?: boolean }) {
  const titles = everySiteTitles(besideSite);
  const design = useDesign();
  const state = useBlocking((s) => s.state);
  const nightShade = useEngines((s) => s.nightShade);
  const swipe = usePreferences((p) => p.swipeNavigation);
  const collapses = bottomBarCollapses(design, usePreferences((p) => p.collapsesBottomBar));
  const enabledLists = state?.lists.filter((list) => list.isEnabled).length ?? 0;
  const trusted = state?.exemptHosts.length ?? 0;
  return (
    <>
      <Section title={titles.blocking ?? "Content blocking"}>
        <Toggle isOn={state?.blocksAds ?? true} onIsOnChange={(on) => setBlockingCategory("ads", on)} modifiers={modifierList(settingsSwitchStyle())}>
          <ExpoRowText title="Block ads" />
        </Toggle>
        <Toggle isOn={state?.blocksTrackers ?? true} onIsOnChange={(on) => setBlockingCategory("trackers", on)} modifiers={modifierList(settingsSwitchStyle())}>
          <ExpoRowText title="Block trackers" />
        </Toggle>
        <Toggle isOn={state?.hidesCookieBanners ?? true} onIsOnChange={(on) => setBlockingCategory("cookieBanners", on)} modifiers={modifierList(settingsSwitchStyle())}>
          <ExpoRowText title="Block cookie banners" />
        </Toggle>
        <RouteRow route={{ page: "filterLists" }} title="Filter lists" value={formatNumber(enabledLists)} openRoute={openRoute} />
        <RouteRow route={{ page: "trustedSites" }} title="Trusted sites" value={trusted ? formatNumber(trusted) : "None"} openRoute={openRoute} />
      </Section>
      <Section title={titles.browsing ?? "Browsing"}>
        <Picker label={<ExpoRowText title={titles.nightShade} />} selection={nightShade} onSelectionChange={setDefaultNightShade} modifiers={[pickerStyle("menu"), tint("secondary")]}>
          {NIGHT_SHADE.map((option) => (
            <Text key={option.id} modifiers={[tag(option.id)]}>
              {option.title}
            </Text>
          ))}
        </Picker>
        <Picker label={<ExpoRowText title="Swipe to navigate" />} selection={swipe} onSelectionChange={setSwipeNavigation} modifiers={[pickerStyle("menu"), tint("secondary")]}>
          {SWIPE_NAVIGATION.map((option) => (
            <Text key={option.id} modifiers={[tag(option.id)]}>
              {option.title}
            </Text>
          ))}
        </Picker>
        <Toggle isOn={collapses} onIsOnChange={setCollapsesBottomBar} modifiers={modifierList(settingsSwitchStyle())}>
          <ExpoRowText title="Collapse bottom bar" />
        </Toggle>
      </Section>
    </>
  );
}

function RouteRow({ route, title, value, openRoute }: { route: SettingsRoute; title: string; value: string; openRoute?: (route: SettingsRoute) => void }) {
  const row = (
    <LabeledContent label={<ExpoRowText title={title} />}>
      <Text>{value}</Text>
    </LabeledContent>
  );
  if (!openRoute) return <NavigationLink value={settingsRouteKey(route)}>{row}</NavigationLink>;
  return (
    <Button onPress={() => openRoute(route)} modifiers={[tint("primary")]}>
      <HStack spacing={ROUTE_CHEVRON_GAP}>
        {row}
        <Image systemName="chevron.right" size={ROUTE_CHEVRON} modifiers={[foregroundStyle(TERTIARY), font({ weight: "semibold" }), accessibilityHidden(true)]} />
      </HStack>
    </Button>
  );
}

function AllowedSites() {
  const listed = useSitePermissions((s) => s.listed);
  const grants = useSitePermissions((s) => s.grants);
  useWhenOpened(() => {
    void refreshSitePermissions();
  });
  if (!listed || !grants.length) return null;
  return (
    <Section title="Permissions">
      {grants.map((grant) => (
        <AllowedSite key={grant.origin} grant={grant} />
      ))}
    </Section>
  );
}

function AllowedSite({ grant }: { grant: SitePermissionGrant }) {
  const [asking, setAsking] = useState(false);
  const kinds = sortedPermissions(grant.permissions);
  const summary = permissionSummary(kinds);
  return (
    <ConfirmationDialog title={grant.host} isPresented={asking} onIsPresentedChange={setAsking} titleVisibility="visible">
      <ConfirmationDialog.Trigger>
        <SwipeActions>
          <Button onPress={() => setAsking(true)} modifiers={[tint("primary")]}>
            <HStack spacing={SITE_ROW_GAP} modifiers={[accessibilityElement("combine"), accessibilityHint("Revoke access")]}>
              <RNHostView matchContents>
                <View style={{ width: SITE_FAVICON, height: SITE_FAVICON }}>
                  <Favicon iconUrl={null} pageUrl={grant.origin} size={SITE_FAVICON} />
                </View>
              </RNHostView>
              <VStack alignment="leading" spacing={2} modifiers={[frame({ maxWidth: FILL, alignment: "leading" })]}>
                <Text>{grant.host}</Text>
                <Text modifiers={[font({ textStyle: "footnote" }), foregroundStyle(SECONDARY)]}>{summary}</Text>
              </VStack>
            </HStack>
          </Button>
          <SwipeActions.Actions edge="trailing">
            <Button role="destructive" label="Revoke" onPress={() => void revokeSiteAccess(grant.origin)} />
          </SwipeActions.Actions>
        </SwipeActions>
      </ConfirmationDialog.Trigger>
      <ConfirmationDialog.Actions>
        {kinds.length > 1 ? kinds.map((kind) => <Button key={kind} role="destructive" label={`Revoke ${PERMISSION_NAMES[kind]}`} onPress={() => void revokeSiteAccess(grant.origin, kind)} />) : null}
        <Button role="destructive" label={kinds.length > 1 ? "Revoke All" : `Revoke ${summary}`} onPress={() => void revokeSiteAccess(grant.origin)} />
      </ConfirmationDialog.Actions>
      <ConfirmationDialog.Message>
        <Text>{`Allowed: ${summary}`}</Text>
      </ConfirmationDialog.Message>
    </ConfirmationDialog>
  );
}

const SITE_FAVICON = 22;
const ROUTE_CHEVRON = 13;
const ROUTE_CHEVRON_GAP = 8;
const SITE_ROW_GAP = 12;
