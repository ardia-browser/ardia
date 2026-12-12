import AppIntents
import Foundation

public nonisolated struct SearchControlIntent: AppIntent {
  public static let title: LocalizedStringResource = "Search"
  public static let isDiscoverable = false
  public static let supportedModes: IntentModes = .foreground

  public init() {}

  @MainActor
  public func perform() async throws -> some IntentResult {
    SystemLinkCenter.shared.deliver(.search(query: nil))
    return .result()
  }
}

public nonisolated struct VoiceSearchControlIntent: AppIntent {
  public static let title: LocalizedStringResource = "Voice Search"
  public static let isDiscoverable = false
  public static let supportedModes: IntentModes = .foreground

  public init() {}

  @MainActor
  public func perform() async throws -> some IntentResult {
    SystemLinkCenter.shared.deliver(.voiceSearch)
    return .result()
  }
}

public nonisolated struct IncognitoControlIntent: AppIntent {
  public static let title: LocalizedStringResource = "New Incognito Tab"
  public static let isDiscoverable = false
  public static let supportedModes: IntentModes = .foreground

  public init() {}

  @MainActor
  public func perform() async throws -> some IntentResult {
    SystemLinkCenter.shared.deliver(.incognito)
    return .result()
  }
}
