import { PICTURE_IN_PICTURE_COPY } from "../../state/media/copy";
import { settingsRouteOffered, type SettingsRoute } from "../../state/settings/nav";
import type { settingsTint, SettingsTintName } from "../ui";

export type SettingsPanePage = Extract<
  SettingsRoute["page"],
  "general" | "passwords" | "tabs" | "pictureInPicture" | "appearance" | "search" | "siteSettings" | "experimental"
>;

export type SettingsPaneTint = SettingsTintName & keyof typeof settingsTint;

export type SettingsPaneItem = {
  page: SettingsPanePage;
  title: string;
  tint: SettingsPaneTint;
};

export const SETTINGS_ROOT_PANES: readonly SettingsPaneItem[] = [
  { page: "general", title: "General", tint: "neutral" },
  { page: "passwords", title: "Passwords", tint: "green" },
  { page: "tabs", title: "Tabs", tint: "orange" },
  { page: "pictureInPicture", title: PICTURE_IN_PICTURE_COPY.title, tint: "green" },
  { page: "appearance", title: "Appearance", tint: "nightShade" },
  { page: "search", title: "Search", tint: "blue" },
  { page: "siteSettings", title: "Site settings", tint: "bottomBar" },
  { page: "experimental", title: "Experimental", tint: "purple" },
];

export const settingsPaneShown = (page: SettingsPanePage, experimentalOffered: () => boolean) =>
  page === "experimental" ? experimentalOffered() : page === "pictureInPicture" ? settingsRouteOffered({ page: "pictureInPicture" }) : true;

export const visibleSettingsPanes = (experimentalOffered: () => boolean) =>
  SETTINGS_ROOT_PANES.filter((pane) => settingsPaneShown(pane.page, experimentalOffered));
