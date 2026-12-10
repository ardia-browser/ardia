import ArdiaSystem
import Foundation

nonisolated enum WidgetLinkKey {
  static func current() -> LinkKey? {
    LinkKeyStore.shared?.loadOrCreate()
  }
}
