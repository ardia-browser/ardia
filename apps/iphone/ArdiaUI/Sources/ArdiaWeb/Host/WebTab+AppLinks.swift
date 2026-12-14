#if canImport(UIKit) && canImport(WebKit)
import Foundation
import UIKit
import WebKit

extension WebSession {
  private static var hostsWithoutApps = AppLinkMisses()

  func openInApp(_ url: URL) async -> Bool {
    guard opensAppLinks() else { return false }
    let host = url.host()?.lowercased()
    if let host, Self.hostsWithoutApps.contains(host, at: .now) { return false }
    let opened = await UIApplication.shared.open(url, options: [.universalLinksOnly: true])
    if !opened, let host { Self.hostsWithoutApps.insert(host, at: .now) }
    return opened
  }
}

extension WebTab {
  var pageApp: PageApp? {
    guard let app = state.app, let url = state.url, app.isFor(url) else { return nil }
    return app
  }

  func findPageApp() {
    guard let webView, let url = webView.url, NavigationPolicy.isWebPage(url) else { return }
    Task { [weak self, weak webView] in
      guard let webView else { return }
      let content = try? await webView.callAsyncJavaScript(PageApp.script, arguments: [:], in: nil, contentWorld: .defaultClient) as? String
      guard let self, webView === self.webView, webView.url == url else { return }
      self.state.app = content.flatMap { PageApp(meta: $0, page: url) }
    }
  }

  public func openInApp() {
    guard let url = state.url, NavigationPolicy.isWebPage(url) else { return }
    let store = pageApp?.storeURL
    Task { [weak self] in
      let opened = await UIApplication.shared.open(url, options: [.universalLinksOnly: true])
      guard !opened, let self, let store else { return }
      self.askToOpenExternal(store, app: .appStore)
    }
  }
}
#endif
