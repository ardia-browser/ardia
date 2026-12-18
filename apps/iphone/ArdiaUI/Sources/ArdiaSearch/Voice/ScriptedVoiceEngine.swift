import ArdiaShell
import Foundation

public final class ScriptedVoiceEngine: VoiceEngine {
  public let level = VoiceLevel()
  private var script: VoiceScript
  private var run: Task<Void, Never>?
  private var heard: [String] = []
  private var onSignal: ((VoiceSignal) -> Void)?

  public init(_ script: VoiceScript) {
    self.script = script
  }

  public func access() async -> VoiceAccess {
    Self.access(for: script.access)
  }

  public func requestAccess() async -> VoiceAccess {
    try? await Task.sleep(for: .milliseconds(600))
    script.access = script.answer
    return Self.access(for: script.access)
  }

  public func download(progress: @escaping @Sendable (Double) -> Void) async -> VoiceAccess {
    for step in 1...20 {
      try? await Task.sleep(for: .milliseconds(150))
      progress(Double(step) / 20)
      if script.access == .offline, step == 6 { return .granted(.downloadFailed) }
    }
    script.access = .granted
    return .granted(.installed)
  }

  public func start(_ signal: @escaping (VoiceSignal) -> Void) {
    run?.cancel()
    heard = []
    onSignal = signal
    run = Task { [weak self, words = script.words, level] in
      try? await Task.sleep(for: .milliseconds(120))
      guard !Task.isCancelled else { return }
      signal(.started)
      var phase = 0.0
      for word in words {
        for _ in 0..<8 {
          try? await Task.sleep(for: .milliseconds(40))
          guard !Task.isCancelled else { return }
          phase += 0.9
          level.set(Float(0.45 + 0.4 * abs(sin(phase))))
        }
        guard let self else { return }
        heard.append(word)
        signal(.heard(heard.joined(separator: " "), isFinal: false))
      }
      level.set(0.05)
    }
  }

  public func finish() {
    run?.cancel()
    level.set(0)
    let text = heard.joined(separator: " ")
    let signal = onSignal
    run = Task {
      try? await Task.sleep(for: .milliseconds(150))
      guard !Task.isCancelled else { return }
      signal?(.heard(text, isFinal: true))
    }
  }

  public func cancel() {
    run?.cancel()
    run = nil
    onSignal = nil
    level.set(0)
  }

  static func access(for access: VoiceScript.Access) -> VoiceAccess {
    switch access {
    case .granted: .granted(.installed)
    case .notAsked: .notAsked
    case .denied: .denied
    case .restricted: .restricted
    case .download, .offline: .granted(.needsDownload)
    case .unsupported: .granted(.unsupported)
    }
  }
}
