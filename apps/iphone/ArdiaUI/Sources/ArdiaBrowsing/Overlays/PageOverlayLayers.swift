#if canImport(UIKit)
import ArdiaDesign
import ArdiaShell
import ArdiaWeb
import Foundation
import SwiftUI
import UIKit

struct SaveOfferLayer: View {
  let tab: WebTab
  let safeTop: CGFloat

  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  var body: some View {
    if let offer = tab.state.saveOffer {
      PasswordSaveBanner(offer: offer) { choice in tab.answerSave(offer, save: choice ?? false) }
        .frame(maxHeight: .infinity, alignment: .top)
        .padding(.top, safeTop + Spacing.tight)
        .transition(OverlayMotion.banner(reduceMotion: reduceMotion))
    }
  }
}

struct LoginOfferPill: ViewModifier {
  let tab: WebTab
  let bottomPadding: CGFloat

  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  func body(content: Content) -> some View {
    content.overlay(alignment: .bottom) {
      if let offer = tab.state.loginOffer {
        PasswordFillPill(offer: offer, fill: { tab.fill($0) }, dismiss: { tab.dismissLoginOffer() })
          .padding(.bottom, bottomPadding)
          .transition(OverlayMotion.pill(reduceMotion: reduceMotion))
      }
    }
  }
}

struct PageHandoff: ViewModifier {
  let page: PageState
  let tabID: String

  func body(content: Content) -> some View {
    let webpage = HandoffRules.webpage(page.shareableURL, isPrivate: page.isPrivate)
    let title = page.title
    content.userActivity(NSUserActivityTypeBrowsingWeb, isActive: webpage != nil) { activity in
      activity.webpageURL = webpage
      activity.title = title
      activity.targetContentIdentifier = tabID
      activity.isEligibleForHandoff = true
      activity.isEligibleForSearch = false
      activity.isEligibleForPrediction = false
      activity.isEligibleForPublicIndexing = false
    }
  }
}

struct MiniPlayerDockReport: ViewModifier {
  let page: PageState
  let presentation: BarPresentation
  let dark: Bool

  @Environment(AppModel.self) private var model

  func body(content: Content) -> some View {
    let dock = MiniPlayerDock(fold: presentation == .folded ? 1 : 0, hidden: presentation == .hidden || page.summary != nil, dark: dark)
    content.onChange(of: dock, initial: true) { _, dock in
      if model.miniPlayerDock != dock { model.miniPlayerDock = dock }
    }
  }
}
#endif
