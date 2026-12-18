#if canImport(UIKit) && canImport(WebKit) && canImport(Translation)
import ArdiaShell
import Foundation
import NaturalLanguage
import Translation
import WebKit

extension WebTab {
  private var translationWorld: WKContentWorld { .world(name: PageTranslationScripts.worldName) }

  func resetTranslation() {
    state.language = nil
    state.translationAvailability = nil
    state.translation = .original
    state.translationRequest = nil
  }

  func detectPageLanguage() {
    Task { [weak self] in await self?.settleTranslation() }
  }

  public func settleTranslation() async {
    guard let webView, let url = webView.url, NavigationPolicy.isWebPage(url) else { return }
    let target = session?.translationTarget() ?? PageTranslation.systemLanguage()
    let body = try? await webView.callAsyncJavaScript(
      PageTranslationScripts.sample, arguments: ["limit": PageTranslationLimits.sample], in: nil, contentWorld: translationWorld)
    guard webView === self.webView, webView.url == url, let found = body as? [String: Any] else { return }
    let declared = String((found["lang"] as? String ?? "").prefix(16))
    let sample = String((found["sample"] as? String ?? "").prefix(PageTranslationLimits.sample))
    if found["translated"] as? Bool == true, state.translation == .original { state.translation = .translated }
    let best = await PageLanguageReader.read(sample)
    guard webView.url == url,
      let language = PageTranslation.pageLanguage(declared: declared, detected: best?.code, confidence: best?.confidence ?? 0, sampleLength: sample.count)
    else { return }
    state.language = language
    let status = await LanguageAvailability().status(from: Locale.Language(identifier: language), to: Locale.Language(identifier: target))
    guard webView.url == url, state.language == language else { return }
    state.translationAvailability =
      switch status {
      case .installed: .installed
      case .supported: .needsDownload
      default: .unsupported
      }
  }

  public func requestTranslation(into target: String) {
    guard let source = state.language, state.translation == .original else { return }
    let attempt = (state.translationRequest?.attempt ?? 0) + 1
    state.translationRequest = PageTranslationRequest(source: source, target: target, attempt: attempt)
  }

  public func translatePage(using session: TranslationSession) async {
    guard let webView, state.translation == .original, state.translationRequest != nil else { return }
    let page = webView.url
    state.translation = .translating
    let collected = try? await webView.callAsyncJavaScript(
      PageTranslationScripts.collect,
      arguments: ["maxNodes": PageTranslationLimits.nodes, "maxLength": PageTranslationLimits.nodeLength, "maxTotal": PageTranslationLimits.total],
      in: nil, contentWorld: translationWorld)
    let texts = (collected as? [Any])?.compactMap { $0 as? String } ?? []
    guard !texts.isEmpty, webView.url == page else { return finishTranslation(translated: false) }
    var applied = 0
    var pending: [[Any]] = []
    let requests = texts.indices.map { TranslationSession.Request(sourceText: texts[$0], clientIdentifier: String($0)) }
    do {
      for try await response in session.translate(batch: requests) {
        guard webView === self.webView, webView.url == page, state.translation == .translating else { break }
        guard let index = response.clientIdentifier.flatMap(Int.init), texts.indices.contains(index) else { continue }
        pending.append([index, String(response.targetText.prefix(PageTranslationLimits.nodeLength * 2))])
        if pending.count >= PageTranslationLimits.batch {
          applied += await apply(pending, to: webView)
          pending.removeAll()
        }
      }
      applied += await apply(pending, to: webView)
      guard state.translation == .translating else { return }
      finishTranslation(translated: applied > 0, quietly: webView.url != page)
    } catch {
      if applied > 0 { await restoreOriginal() }
      let cancelled = error is CancellationError || (error as? CocoaError)?.code == .userCancelled
      finishTranslation(translated: false, quietly: cancelled)
    }
  }

  private func apply(_ items: [[Any]], to webView: WKWebView) async -> Int {
    guard !items.isEmpty, webView === self.webView, state.translation == .translating else { return 0 }
    let result = try? await webView.callAsyncJavaScript(PageTranslationScripts.apply, arguments: ["items": items], in: nil, contentWorld: translationWorld)
    return (result as? Int) ?? 0
  }

  public func showOriginal() {
    guard state.translation != .original else { return }
    state.translation = .original
    Task { await restoreOriginal() }
  }

  private func restoreOriginal() async {
    guard let webView else { return }
    _ = try? await webView.callAsyncJavaScript(PageTranslationScripts.restore, arguments: [:], in: nil, contentWorld: translationWorld)
  }

  private func finishTranslation(translated: Bool, quietly: Bool = false) {
    state.translation = translated ? .translated : .original
    state.translationRequest = nil
    if !translated, !quietly { session?.model?.toasts.show(.translationFailed()) }
  }
}

nonisolated enum PageLanguageReader {
  @concurrent static func read(_ sample: String) async -> (code: String, confidence: Double)? {
    let recognizer = NLLanguageRecognizer()
    recognizer.processString(sample)
    return recognizer.languageHypotheses(withMaximum: 1).first.map { ($0.key.rawValue, $0.value) }
  }
}
#endif
