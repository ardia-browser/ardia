import { WINDOW_BUTTON_STYLES, type WindowButtonStyle } from "../../lib/windowChrome";
import type { Settings } from "../../state/settings/settings";
import type { Option } from "../ui";

const CHOICES: Option<Settings["windowButtons"]>[] = [
  { value: "native", title: "Native" },
  { value: "trafficLights", title: "Traffic lights" },
  { value: "hidden", title: "Hidden" },
];

const COPY = {
  desktop: {
    search: "Native, traffic lights, or none.",
    descriptions: {
      native: "Follows your desktop's button layout.",
      trafficLights: "Close, minimize and maximize at the top left.",
      hidden: "No window buttons; keeps the menu button in the header.",
    },
  },
  mac: {
    search: "Native traffic lights, or none.",
    descriptions: {
      native: "Close, minimize and zoom at the top left.",
      trafficLights: "Close, minimize and zoom at the top left.",
      hidden: "No window buttons and no space kept for them.",
    },
  },
} as const;

const copyFor = (styles: readonly WindowButtonStyle[]) => styles.includes("trafficLights") ? COPY.desktop : COPY.mac;

export const windowButtonChoices = (styles: readonly WindowButtonStyle[] = WINDOW_BUTTON_STYLES): Option<Settings["windowButtons"]>[] =>
  CHOICES.filter(({ value }) => styles.includes(value));

export const windowButtonDescription = (style: WindowButtonStyle, styles: readonly WindowButtonStyle[] = WINDOW_BUTTON_STYLES): string =>
  copyFor(styles).descriptions[style];

export const windowButtonSearchDescription = (styles: readonly WindowButtonStyle[] = WINDOW_BUTTON_STYLES): string => copyFor(styles).search;
