import { isHistoryUrl, isWebPageUrl } from "../../lib/url";
import { pluginPlatformPreview } from "../plugins/preview";

export const keepsInHistory = (url: string) => (pluginPlatformPreview() ? isHistoryUrl(url) : isWebPageUrl(url));
