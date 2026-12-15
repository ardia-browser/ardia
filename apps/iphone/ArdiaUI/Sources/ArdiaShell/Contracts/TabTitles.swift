import SwiftUI

@MainActor
public protocol TabTitles: AnyObject {
  func storedTitle(for tabID: String) -> String?
}

nonisolated extension EnvironmentValues {
  @Entry public var tabTitles: (any TabTitles)?
}
