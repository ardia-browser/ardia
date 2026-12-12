import AppIntents
import Foundation

public struct OpenTabIntent: OpenIntent {
  public static let title: LocalizedStringResource = "Open Tab"
  public static let description = IntentDescription("Switches to one of your tabs in Ardia.")
  public static let supportedModes: IntentModes = .foreground

  @Parameter(title: "Tab")
  public var target: TabEntity

  public init() {}

  @MainActor
  public func perform() async throws -> some IntentResult {
    guard let id = IntentInput.tabID(target.id),
      SystemLinkCenter.shared.openTabs().contains(where: { $0.id.lowercased() == id })
    else { throw IntentFailure.tabGone }
    SystemLinkCenter.shared.deliver(.tab(id: id))
    return .result()
  }
}
