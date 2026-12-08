#if canImport(UIKit)
import UIKit
import WebKit

@MainActor
final class LinkPreviewController: UIViewController, WKNavigationDelegate {
  private let link: URL
  private let configuration: WKWebViewConfiguration
  private var webView: WKWebView?

  init(link: URL, dataStore: WKWebsiteDataStore, prepare: (WKUserContentController) -> Void) {
    self.link = link
    configuration = WebTab.makeConfiguration(dataStore: dataStore)
    configuration.mediaTypesRequiringUserActionForPlayback = .all
    configuration.allowsPictureInPictureMediaPlayback = false
    configuration.allowsAirPlayForMediaPlayback = false
    prepare(configuration.userContentController)
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  override func loadView() {
    let webView = WKWebView(frame: .zero, configuration: configuration)
    webView.navigationDelegate = self
    webView.allowsLinkPreview = false
    webView.isUserInteractionEnabled = false
    webView.backgroundColor = .systemBackground
    webView.load(URLRequest(url: link))
    self.webView = webView
    view = webView
  }

  func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
    guard let target = navigationAction.request.url, !navigationAction.shouldPerformDownload else { return .cancel }
    return ExternalLinks.route(target, isMainFrame: navigationAction.targetFrame?.isMainFrame ?? true) == .web ? .allow : .cancel
  }

  func webView(_ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse) async -> WKNavigationResponsePolicy {
    navigationResponse.canShowMIMEType ? .allow : .cancel
  }

  isolated deinit {
    webView?.stopLoading()
  }
}
#endif
