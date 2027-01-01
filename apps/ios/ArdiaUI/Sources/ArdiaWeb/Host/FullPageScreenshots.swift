#if os(iOS)
import ArdiaShell
import UIKit
import WebKit

final class FullPageScreenshots: NSObject, UIScreenshotServiceDelegate {
  private static let uncoveredShare: CGFloat = 0.5

  private weak var session: WebSession?

  init(session: WebSession) {
    self.session = session
  }

  func adoptScenes() {
    for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
      scene.screenshotService?.delegate = self
    }
  }

  func screenshotService(_ screenshotService: UIScreenshotService, generatePDFRepresentationWithCompletion completionHandler: @escaping (Data?, Int, CGRect) -> Void) {
    Task {
      let answer = await fullPage(in: screenshotService.windowScene)
      completionHandler(answer?.pdf, answer?.spot.page ?? 0, answer?.spot.rect ?? .zero)
    }
  }

  private func fullPage(in scene: UIWindowScene?) async -> (pdf: Data, spot: FullPageSpot)? {
    guard let asked = frontPage(in: scene), let pdf = try? await asked.webView.pdf(), frontPage(in: scene) == asked else { return nil }
    let scroll = asked.webView.scrollView
    let shown = CGRect(origin: scroll.contentOffset, size: scroll.bounds.size)
    return FullPageSpot(showing: shown, of: scroll.contentSize, in: FullPageSpot.pages(of: pdf)).map { (pdf, $0) }
  }

  private func frontPage(in scene: UIWindowScene?) -> FrontPage? {
    guard let session, let model = session.model, session.peek == nil,
      model.shell.surface == .browsing, model.shell.search == nil, !model.shell.isPresenting, !model.shell.isOnboarding,
      let tab = session.liveTab, tab.id == model.tabs.selectedId, !tab.isPrivate,
      tab.state.isOnScreen, tab.state.summary == nil, tab.state.shareableURL != nil,
      let webView = tab.webView, let container = tab.pageContainer, webView.superview === container,
      let window = scene?.keyWindow, webView.window === window, window.rootViewController?.presentedViewController == nil
    else { return nil }
    let frame = webView.convert(webView.bounds, to: window)
    let shown = frame.intersection(window.bounds)
    guard abs(frame.width - webView.bounds.width) < 0.5, abs(frame.height - webView.bounds.height) < 0.5,
      shown.width >= window.bounds.width * Self.uncoveredShare, shown.height >= window.bounds.height * Self.uncoveredShare,
      window.hitTest(CGPoint(x: shown.midX, y: shown.midY), with: nil)?.isDescendant(of: webView) == true
    else { return nil }
    return FrontPage(webView: webView, tab: tab.id, loads: tab.loads, url: tab.pageURL, width: webView.scrollView.contentSize.width)
  }
}

private struct FrontPage: Equatable {
  let webView: WKWebView
  let tab: String
  let loads: [Int]
  let url: URL?
  let width: CGFloat
}
#endif
