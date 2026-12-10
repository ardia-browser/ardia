import CoreSpotlight
import Foundation
import os

public enum SpotlightProbe {
  public static let argument = "-ArdiaSpotlightProbe"
  static let log = Logger(subsystem: "com.ardia.browser.ios", category: "spotlight-probe")

  public static func run(after delay: Duration = .seconds(6)) {
    Task {
      try? await Task.sleep(for: delay)
      let query = CSSearchQuery(queryString: "title == \"*\"", queryContext: CSSearchQueryContext())
      var titles: [String] = []
      do {
        for try await result in query.results {
          titles.append(result.item.attributeSet.title ?? "")
        }
      } catch {
        log.error("spotlight probe failed")
        return
      }
      log.notice("spotlight probe found \(titles.count, privacy: .public) items: \(titles.sorted().joined(separator: " | "), privacy: .public)")
    }
  }
}
