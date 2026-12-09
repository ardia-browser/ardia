import Foundation
#if canImport(UIKit)
import UIKit
#endif

public protocol BackgroundWork {
  func run(named name: String, _ work: @escaping () async -> Void)
}

public struct ImmediateBackgroundWork: BackgroundWork {
  public init() {}

  public func run(named name: String, _ work: @escaping () async -> Void) {
    Task { await work() }
  }
}

#if canImport(UIKit)
public struct SystemBackgroundWork: BackgroundWork {
  public init() {}

  public func run(named name: String, _ work: @escaping () async -> Void) {
    let assertion = BackgroundAssertion()
    assertion.identifier = UIApplication.shared.beginBackgroundTask(withName: name) {
      MainActor.assumeIsolated { assertion.end() }
    }
    Task {
      await work()
      assertion.end()
    }
  }
}

final class BackgroundAssertion {
  var identifier = UIBackgroundTaskIdentifier.invalid

  func end() {
    guard identifier != .invalid else { return }
    UIApplication.shared.endBackgroundTask(identifier)
    identifier = .invalid
  }
}
#endif
