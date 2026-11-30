import type { ConsentToken } from "./choice";
import { consentOrNow, countFor } from "./countFor";

let opens = 0;
let noArticle = 0;
let checked = 0;
let withoutArticle = 0;
let lookChanges = 0;
let themeChanges = 0;
let widthChanges = 0;

export const noteReaderOpened = (consent?: ConsentToken | null) => countFor(consentOrNow(consent), () => void opens++);
export const noteReaderLookChanged = () => countFor(consentOrNow(undefined), () => void lookChanges++);
export const noteReaderThemeChanged = () => countFor(consentOrNow(undefined), () => void (themeChanges++, lookChanges++));
export const noteReaderWidthChanged = () => countFor(consentOrNow(undefined), () => void (widthChanges++, lookChanges++));
export const noteReaderNoArticle = (consent?: ConsentToken | null) => countFor(consentOrNow(consent), () => void noArticle++);

export function noteReaderCheck(readerable: boolean, consent?: ConsentToken | null) {
  countFor(consentOrNow(consent), () => void (checked++, !readerable && withoutArticle++));
}

export function takeReaderCounts() {
  const taken = {
    reader_opens: opens,
    reader_no_article: noArticle,
    reader_pages_checked: checked,
    reader_pages_without_article: withoutArticle,
    reader_look_changes: lookChanges,
    reader_theme_changes: themeChanges,
    reader_width_changes: widthChanges,
  };
  opens = 0;
  noArticle = 0;
  checked = 0;
  withoutArticle = 0;
  lookChanges = 0;
  themeChanges = 0;
  widthChanges = 0;
  return taken;
}
