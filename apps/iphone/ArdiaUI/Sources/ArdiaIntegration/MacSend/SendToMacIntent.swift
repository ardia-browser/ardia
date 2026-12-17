import AppIntents
import ArdiaSystem
import Foundation

public struct SendToMacIntent: AppIntent {
  public static let title: LocalizedStringResource = "Send to Space"
  public static let description = IntentDescription("Sends a page to a Space in Ardia on your computer.")
  public static let authenticationPolicy: IntentAuthenticationPolicy = .requiresLocalDeviceAuthentication
  public static let supportedModes: IntentModes = .background

  @Parameter(title: "Page", inputConnectionBehavior: .connectToPreviousIntentResult)
  public var page: URL?

  @Parameter(title: "Space")
  public var space: MacSpaceEntity?

  public static var parameterSummary: some ParameterSummary {
    Summary("Send \(\.$page) to \(\.$space)")
  }

  public init() {}

  public init(page: URL?, space: MacSpaceEntity?) {
    self.page = page
    self.space = space
  }

  @MainActor
  public func perform() async throws -> some IntentResult & ProvidesDialog {
    try await run(with: .shared)
  }

  @MainActor
  func run(with send: MacSend) async throws -> some IntentResult & ProvidesDialog {
    let chosen: MacSendPage
    do {
      chosen = try send.page(for: page)
    } catch {
      guard page != nil else { throw $page.needsValueError("Which page do you want to send?") }
      throw IntentFailure.notWebPage
    }
    let receipt = try await send.send(chosen, spaceID: space?.id)
    return .result(dialog: Self.dialog(for: receipt))
  }

  nonisolated static func dialog(for receipt: MacSendReceipt) -> IntentDialog {
    IntentDialog(message(for: receipt))
  }

  nonisolated static func message(for receipt: MacSendReceipt) -> LocalizedStringResource {
    let mac = receipt.target.mac.name
    switch (receipt.target.space?.name, receipt.isWaiting) {
    case (let space?, false): return "Sending to \(space) on \(mac)."
    case (let space?, true): return "Queued for \(space). It sends when \(mac) is back online."
    case (nil, false): return "Sending to \(mac)."
    case (nil, true): return "Queued. It sends when \(mac) is back online."
    }
  }
}
