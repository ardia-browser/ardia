import Foundation
import Synchronization
import UniformTypeIdentifiers

public struct SharedItem: Equatable, Sendable {
  public enum Content: Equatable, Sendable {
    case page(URL)
    case links([URL])
    case search(String)
    case refused(String)
    case nothing
  }

  public var content: Content
  public var title: String

  public init(content: Content, title: String = "") {
    self.content = content
    self.title = title
  }

  public static let loading = SharedItem(content: .nothing)

  public var url: URL? {
    if case .page(let url) = content { return url }
    return nil
  }

  public var host: String? {
    url?.host(percentEncoded: false).map { $0.hasPrefix("www.") ? String($0.dropFirst(4)) : $0 }
  }

  public var displayTitle: String {
    title.isEmpty ? (host ?? "") : title
  }

  public func choosing(_ url: URL) -> SharedItem {
    SharedItem(content: .page(url), title: "")
  }
}

public enum ShareInput {
  public static let textLimit = 64 * 1024
  public static let rawTextLimit = 1024 * 1024
  public static let providerLimit = 16
  public static let linkLimit = 10
  public static let deadline: Duration = .seconds(3)
  public static let preprocessingKey = "NSExtensionJavaScriptPreprocessingResultsKey"

  public enum Loaded: Equatable, Sendable {
    case page(url: String, title: String)
    case url(URL)
    case text(String)
  }

  public struct Request {
    public var providers: [NSItemProvider]
    public var contextTitle: String

    public init(providers: [NSItemProvider], contextTitle: String) {
      self.providers = providers
      self.contextTitle = contextTitle
    }
  }

  public static func request(from items: [NSExtensionItem]) -> Request {
    let providers = Array(items.flatMap { $0.attachments ?? [] }.prefix(providerLimit))
    let title = items.lazy.compactMap { $0.attributedContentText?.string ?? $0.attributedTitle?.string }.first ?? ""
    return Request(providers: providers, contextTitle: title)
  }

  @concurrent
  public static func read(_ request: sending Request, deadline: Duration = deadline) async -> SharedItem {
    let loaded = await load(request.providers, deadline: deadline)
    return resolve(loaded, contextTitle: request.contextTitle)
  }

  public static func resolve(_ loaded: [Loaded], contextTitle: String) -> SharedItem {
    var web: [URL] = []
    var refused: String?
    var title = ""
    var texts: [String] = []
    func take(_ url: URL) {
      switch SharedLink.check(url.absoluteString) {
      case .success(let clean):
        if !web.contains(clean) { web.append(clean) }
      case .failure:
        if refused == nil { refused = url.scheme?.lowercased() ?? "" }
      }
    }
    for item in loaded {
      switch item {
      case .page(let url, let pageTitle):
        if let parsed = URL(string: url) {
          take(parsed)
          if title.isEmpty, SharedLink.sendable(url) != nil { title = pageTitle }
        }
      case .url(let url):
        take(url)
      case .text(let text):
        texts.append(text)
      }
    }
    if web.isEmpty {
      for text in texts {
        for link in links(in: text) { take(link) }
        if let scheme = refusedScheme(in: text), refused == nil { refused = scheme }
      }
    }
    if title.isEmpty { title = contextTitle }
    if title.isEmpty, web.count == 1, let text = texts.first, links(in: text).count <= 1 {
      let stripped = text.replacingOccurrences(of: web[0].absoluteString, with: "")
      title = stripped
    }
    let cleanTitle = sanitizedTitle(title)
    switch web.count {
    case 0:
      if let refused { return SharedItem(content: .refused(refused)) }
      if let query = texts.lazy.map({ $0.trimmingCharacters(in: .whitespacesAndNewlines) }).first(where: { !$0.isEmpty }) {
        return SharedItem(content: .search(query))
      }
      return SharedItem(content: .nothing)
    case 1:
      return SharedItem(content: .page(web[0]), title: cleanTitle == web[0].absoluteString ? "" : cleanTitle)
    default:
      return SharedItem(content: .links(Array(web.prefix(linkLimit))))
    }
  }

  static func sanitizedTitle(_ title: String) -> String {
    guard title.utf8.count <= textLimit else { return "" }
    let pattern = #"([a-zA-Z][a-zA-Z0-9+.-]*://)[^\s/?#<>"\p{Cc}]+@"#
    return SharedLink.title(title.replacingOccurrences(of: pattern, with: "$1", options: .regularExpression))
  }

  static func links(in text: String) -> [URL] {
    let bounded = String(text.prefix(textLimit))
    guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return [] }
    let range = NSRange(bounded.startIndex..., in: bounded)
    var found: [URL] = []
    for match in detector.matches(in: bounded, range: range) {
      guard let url = match.url, SharedLink.sendable(url.absoluteString) != nil, !found.contains(url) else { continue }
      found.append(url)
      if found.count > linkLimit { break }
    }
    return found
  }

  static func refusedScheme(in text: String) -> String? {
    let trimmed = text.prefix(textLimit).trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    for scheme in ["javascript", "file", "data"] where trimmed.hasPrefix(scheme + ":") { return scheme }
    return nil
  }

  static func load(_ providers: [NSItemProvider], deadline: Duration) async -> [Loaded] {
    guard !providers.isEmpty else { return [] }
    let gather = Gather(expected: providers.count)
    return await withCheckedContinuation { continuation in
      gather.start(continuation)
      for (index, provider) in providers.enumerated() {
        loadOne(provider, provisional: { gather.put($0, at: index, finished: false) }) { gather.put($0, at: index) }
      }
      Task {
        try? await Task.sleep(for: deadline)
        gather.expire()
      }
    }
  }

  static func loadOne(_ provider: NSItemProvider, provisional: @escaping @Sendable (Loaded) -> Void, done: @escaping @Sendable (Loaded?) -> Void) {
    nonisolated(unsafe) let provider = provider
    let loadText: @Sendable (URL?) -> Void = { url in
      let preferred = url.map(Loaded.url)
      guard provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) else { return done(preferred) }
      _ = provider.loadObject(ofClass: String.self) { text, error in
        guard error == nil, let text, let loaded = Self.text(from: text) else { return done(preferred) }
        if let url, URL(string: text.trimmingCharacters(in: .whitespacesAndNewlines)) != url { return done(preferred) }
        done(loaded)
      }
    }
    let loadURL: @Sendable () -> Void = {
      guard provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) else { return loadText(nil) }
      _ = provider.loadObject(ofClass: URL.self) { url, error in
        guard error == nil, let url else { return loadText(nil) }
        let raw = url.absoluteString
        guard raw.utf8.count <= SharedLink.urlLimit,
          raw.removingPercentEncoding?.contains(where: \.isWhitespace) == true
        else { return done(.url(url)) }
        provisional(.url(url))
        loadText(url)
      }
    }
    guard provider.hasItemConformingToTypeIdentifier(UTType.propertyList.identifier) else { return loadURL() }
    provider.loadItem(forTypeIdentifier: UTType.propertyList.identifier, options: nil) { item, error in
      if error == nil, let page = page(from: item) { done(page) }
      else { loadURL() }
    }
  }

  static func page(from item: (any NSSecureCoding)?) -> Loaded? {
    guard let dictionary = item as? [String: Any],
      let results = dictionary[preprocessingKey] as? [String: Any],
      let url = results["url"] as? String, url.utf8.count <= SharedLink.urlLimit, URL(string: url)?.scheme != nil
    else { return nil }
    let title = sanitizedTitle(results["title"] as? String ?? "")
    return .page(url: url, title: title)
  }

  static func text(from raw: String) -> Loaded? {
    guard !raw.isEmpty, raw.utf8.count <= rawTextLimit else { return nil }
    return .text(String(raw.utf8.prefix(textLimit)) ?? String(raw.prefix(textLimit / 4)))
  }

  final class Gather: Sendable {
    struct State {
      var slots: [Loaded?]
      var remaining: Int
      var continuation: CheckedContinuation<[Loaded], Never>?
    }

    private let state: Mutex<State>

    init(expected: Int) {
      state = Mutex(State(slots: Array(repeating: nil, count: expected), remaining: expected, continuation: nil))
    }

    func start(_ continuation: CheckedContinuation<[Loaded], Never>) {
      state.withLock { $0.continuation = continuation }
    }

    func put(_ loaded: Loaded?, at index: Int, finished: Bool = true) {
      let finished: (CheckedContinuation<[Loaded], Never>, [Loaded])? = state.withLock { state in
        guard state.continuation != nil, state.slots.indices.contains(index) else { return nil }
        state.slots[index] = loaded
        guard finished else { return nil }
        state.remaining -= 1
        guard state.remaining == 0, let continuation = state.continuation else { return nil }
        state.continuation = nil
        return (continuation, state.slots.compactMap(\.self))
      }
      if let finished { finished.0.resume(returning: finished.1) }
    }

    func expire() {
      let finished: (CheckedContinuation<[Loaded], Never>, [Loaded])? = state.withLock { state in
        guard let continuation = state.continuation else { return nil }
        state.continuation = nil
        return (continuation, state.slots.compactMap(\.self))
      }
      if let finished { finished.0.resume(returning: finished.1) }
    }
  }
}
