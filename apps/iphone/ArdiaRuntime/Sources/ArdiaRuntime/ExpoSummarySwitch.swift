import ArdiaCoreKit
import Foundation

nonisolated enum ExpoSummarySwitch {
  static let key = "pageSummaries.enabled"

  static func carry(into settings: MobileSettings, from defaults: UserDefaults = .standard) {
    guard let chosen = defaults.object(forKey: key) as? Bool,
      !settings.all().contains(where: { $0.key == .pageSummaries && $0.isExplicit })
    else { return }
    try? settings.set(key: .pageSummaries, value: .bool(chosen))
  }
}
