import SwiftUI

nonisolated public enum BarButtons: String, CaseIterable, Sendable {
  case newTab
  case backForward

  public init(stored: String?) {
    self = stored.flatMap(Self.init(rawValue:)) ?? .newTab
  }
}

nonisolated extension EnvironmentValues {
  @Entry public var barButtons: BarButtons? = nil
}
