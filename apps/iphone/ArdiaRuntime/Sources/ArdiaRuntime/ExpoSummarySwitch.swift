import ArdiaCoreKit
import Foundation

nonisolated enum ExpoSummarySwitch {
  static let key = "pageSummaries.enabled"

  static func carry(after outcome: LegacyOutcome, into settings: MobileSettings, from defaults: UserDefaults = .standard) {
    guard case .imported = outcome, let chosen = defaults.object(forKey: key) as? Bool,
      !settings.all().contains(where: { $0.key == .pageSummaries && $0.isExplicit })
    else { return }
    try? settings.set(key: .pageSummaries, value: .bool(chosen))
  }
}
