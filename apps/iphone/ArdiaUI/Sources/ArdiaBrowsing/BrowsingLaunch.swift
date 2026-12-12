import Foundation

nonisolated struct BrowsingLaunch: Hashable, Sendable {
  var pageURL: String?
  var findQuery: String?
  var overlay: String?
  var delay: Duration = .seconds(3)

  static let current = BrowsingLaunch(bundle: .main, arguments: ProcessInfo.processInfo.arguments)

  init(pageURL: String? = nil, findQuery: String? = nil) {
    self.pageURL = pageURL
    self.findQuery = findQuery
  }

  init(bundle: Bundle, arguments: [String]) {
    let flag = (bundle.object(forInfoDictionaryKey: "ArdiaTestBuild") as? String)?.uppercased()
    self.init(isTestBuild: flag == "YES", arguments: arguments)
  }

  init(isTestBuild: Bool, arguments: [String]) {
    guard isTestBuild else { return }
    pageURL = Self.value(after: "-ArdiaPageURL", in: arguments)
    findQuery = Self.value(after: "-ArdiaFind", in: arguments)
    overlay = Self.value(after: "-ArdiaPageOverlay", in: arguments)
    if let seconds = Self.value(after: "-ArdiaBrowseDelay", in: arguments).flatMap(Double.init), seconds.isFinite, seconds >= 0, seconds <= 60 {
      delay = .milliseconds(Int(seconds * 1000))
    }
  }

  static func value(after flag: String, in arguments: [String]) -> String? {
    guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1) else { return nil }
    let value = arguments[index + 1]
    guard !value.isEmpty, value.utf8.count <= 4096 else { return nil }
    return value
  }
}
