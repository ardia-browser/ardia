import ArdiaDesign
import ArdiaShell

nonisolated public enum PageMenuFeedback {
  public static func haptic(for action: PageMenuAction) -> HapticEvent? {
    switch action {
    case .copyLink, .toggleReadingList: .success
    case .reader, .setBlockers, .setNightShade, .setDesktopSite, .setZoom, .revoke, .togglePin: nil
    case .back, .forward, .reload, .stop, .editAddress, .find, .share, .summarize, .send, .fillPassword, .translate,
      .print, .addToHomeScreen, .openInDefaultBrowser, .openInApp, .allSiteSettings, .hideDistractingItems, .showHiddenItems:
      .commit
    }
  }
}
