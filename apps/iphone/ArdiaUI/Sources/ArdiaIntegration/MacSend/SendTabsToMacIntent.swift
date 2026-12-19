import AppIntents
import ArdiaSystem
import Foundation

public struct SendTabsToMacIntent: AppIntent {
  public static let title: LocalizedStringResource = "Send Tabs to Space"
  public static let description = IntentDescription("Sends open tabs to a Space in Ardia on your computer.")
  public static let authenticationPolicy: IntentAuthenticationPolicy = .requiresLocalDeviceAuthentication
  public static let supportedModes: IntentModes = .background

  @Parameter(title: "Tabs", requestValueDialog: "Which tabs do you want to send?")
  public var tabs: [TabEntity]

  @Parameter(title: "Space")
  public var space: MacSpaceEntity?

  public static var parameterSummary: some ParameterSummary {
    Summary("Send \(\.$tabs) to \(\.$space)")
  }

  public init() {}

  public init(tabs: [TabEntity], space: MacSpaceEntity?) {
    self.tabs = tabs
    self.space = space
  }

  @MainActor
  public func perform() async throws -> some IntentResult & ProvidesDialog {
    try await run(with: .shared)
  }

  @MainActor
  func run(with send: MacSend) async throws -> some IntentResult & ProvidesDialog {
    let pages = try send.pages(for: tabs.map(\.id))
    let receipt = try await send.sendAll(pages, spaceID: space?.id)
    return .result(dialog: IntentDialog(Self.message(for: receipt)))
  }

  nonisolated static func message(for receipt: MacSendReceipt) -> LocalizedStringResource {
    guard receipt.count > 1 else { return SendToMacIntent.message(for: receipt) }
    let mac = receipt.target.mac.name
    let count = receipt.count
    switch (receipt.target.space?.name, receipt.isWaiting) {
    case (let space?, false): return "Sending \(count) tabs to \(space) on \(mac)."
    case (let space?, true): return "Queued \(count) tabs for \(space). They send when \(mac) is back online."
    case (nil, false): return "Sending \(count) tabs to \(mac)."
    case (nil, true): return "Queued \(count) tabs. They send when \(mac) is back online."
    }
  }
}
