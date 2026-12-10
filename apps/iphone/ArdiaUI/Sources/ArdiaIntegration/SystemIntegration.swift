import ArdiaShell
import ArdiaSystem
import Foundation
import SwiftUI

public final class SystemIntegration {
  public private(set) static var current: SystemIntegration?

  public let signer: AppLinkSigner
  let router: IntentRouter
  let spotlight: SpotlightTabIndexer?
  private let voiceAvailable: () -> Bool

  init(model: AppModel, signer: AppLinkSigner, indexesSpotlight: Bool, tabsIndexed: @escaping () -> Void) {
    self.signer = signer
    router = IntentRouter(model: model, signer: signer)
    voiceAvailable = { [weak model] in model?.canSearchByVoice() ?? false }
    spotlight = indexesSpotlight
      ? SpotlightTabIndexer(tabs: { [weak model] in model.map { IntentRouter.intentTabs($0.tabs) } ?? [] }, indexed: tabsIndexed)
      : nil
  }

  @discardableResult
  public static func install(
    model: AppModel,
    signer: AppLinkSigner,
    indexesSpotlight: Bool = true,
    tabsIndexed: @escaping () -> Void = {}
  ) -> SystemIntegration {
    let integration = SystemIntegration(model: model, signer: signer, indexesSpotlight: indexesSpotlight, tabsIndexed: tabsIndexed)
    current = integration
    let router = integration.router
    SystemLinkCenter.shared.install(handler: router.route) { [weak model] in
      model.map { IntentRouter.intentTabs($0.tabs) } ?? []
    }
    return integration
  }

  public func sceneDidBecomeActive() {
    QuickActions.publish(voiceAvailable: voiceAvailable())
    spotlight?.scheduleUpdate()
  }

  public func sceneWillResignActive() {
    spotlight?.scheduleUpdate()
  }

  public func perform(_ action: QuickAction) {
    router.route(action.request)
  }

  public static func debugScreen(arguments: [String]) -> AnyView? {
    #if os(iOS)
      SystemDebugRoute(arguments: arguments).map { AnyView(SystemDebugScreen(route: $0)) }
    #else
      nil
    #endif
  }
}
