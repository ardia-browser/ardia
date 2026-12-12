import AppIntents
import Foundation

public struct SearchWithArdiaIntent: AppIntent {
  public static let title: LocalizedStringResource = "Search with Ardia"
  public static let description = IntentDescription("Searches the web in Ardia, or opens Ardia ready to type.")
  public static let supportedModes: IntentModes = .foreground

  @Parameter(title: "Search", requestValueDialog: "What do you want to search for?")
  public var query: String?

  public static var parameterSummary: some ParameterSummary {
    Summary("Search the web for \(\.$query)")
  }

  public init() {}

  @MainActor
  public func perform() async throws -> some IntentResult {
    SystemLinkCenter.shared.deliver(.search(query: IntentInput.searchQuery(query)))
    return .result()
  }
}
