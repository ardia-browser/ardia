import ArdiaShell
import Foundation
import Synchronization

nonisolated public enum VoiceSignal: Hashable, Sendable {
  case started
  case heard(String, isFinal: Bool)
  case failed(VoiceIssue)
  case interrupted
}

nonisolated public final class VoiceLevel: Sendable {
  private struct Reading {
    var current: Float = 0
    var peak: Float = 0
  }

  private let reading = Mutex(Reading())

  public init() {}

  public var current: Float { reading.withLock { $0.current } }
  public var peak: Float { reading.withLock { $0.peak } }

  public func set(_ level: Float) {
    reading.withLock {
      $0.current = level
      $0.peak = max($0.peak, level)
    }
  }

  public func reset() {
    reading.withLock { $0 = Reading() }
  }
}

nonisolated public enum VoiceSource: Hashable, Sendable {
  case microphone
  case file(URL)
}

public protocol VoiceEngine: AnyObject {
  var level: VoiceLevel { get }
  func access() async -> VoiceAccess
  func requestAccess() async -> VoiceAccess
  func download(progress: @escaping @Sendable (Double) -> Void) async -> VoiceAccess
  func start(_ signal: @escaping (VoiceSignal) -> Void)
  func finish()
  func cancel()
}

public enum VoiceEngines {
  public static func make(script: VoiceScript?, file: URL?) -> any VoiceEngine {
    if let script { return ScriptedVoiceEngine(script) }
    #if os(iOS)
    return LiveVoiceEngine(source: file.map(VoiceSource.file) ?? .microphone)
    #else
    return ScriptedVoiceEngine(VoiceScript(words: [], access: .unsupported))
    #endif
  }
}
