import ArdiaDesign
import ArdiaShell
import Foundation

nonisolated public enum VoiceModelState: Hashable, Sendable {
  case installed
  case needsDownload
  case downloadFailed
  case unsupported
}

nonisolated public enum VoiceAccess: Hashable, Sendable {
  case notAsked
  case denied
  case restricted
  case granted(VoiceModelState)
}

nonisolated public enum MicrophoneAuthorization: Hashable, Sendable {
  case notDetermined
  case restricted
  case denied
  case authorized
}

nonisolated public enum VoiceIssue: Hashable, Sendable {
  case asking
  case denied
  case restricted
  case downloading
  case downloadFailed
  case unsupported
  case holdAgain
  case nothingHeard
  case microphone
}

nonisolated public enum VoicePhase: Hashable, Sendable {
  case idle
  case arming
  case listening
  case committing
  case cancelled
  case failed(VoiceIssue)
}

nonisolated public enum VoiceEffect: Hashable, Sendable {
  case checkAccess
  case requestAccess
  case download
  case startAudio
  case finishAudio
  case cancelAudio
  case waitForWords(Duration)
  case listenForSilence(Duration)
  case haptic(HapticEvent)
  case commit(String)
  case fold
  case openMenu
}

nonisolated public enum VoiceTiming {
  public static let finishWait: Duration = .milliseconds(700)
  public static let firstWordsGrace: Duration = .seconds(4)
  public static let silenceAfterWords: Duration = .milliseconds(1600)
  public static let cancelRadius: CGFloat = 72
  public static let voicedLevel: Float = 0.35
  public static let longestTranscript = 2048
}

extension VoiceAccess {
  nonisolated public static func from(microphone: MicrophoneAuthorization, model: VoiceModelState) -> VoiceAccess {
    switch microphone {
    case .notDetermined: .notAsked
    case .restricted: .restricted
    case .denied: .denied
    case .authorized: .granted(model)
    }
  }
}

nonisolated public struct VoiceMachine: Hashable, Sendable {
  public private(set) var phase = VoicePhase.idle
  public private(set) var entry = VoiceEntry.handsFree
  public private(set) var transcript = ""
  public private(set) var releaseCancels = false
  private var heardFinal = false
  private var audioRequested = false

  public init() {}

  public var isRecording: Bool { phase == .arming || phase == .listening }
  public var isActive: Bool { isRecording || phase == .committing }

  public mutating func arm(_ entry: VoiceEntry) -> [VoiceEffect] {
    self = VoiceMachine()
    self.entry = entry
    phase = .arming
    return [.checkAccess]
  }

  public mutating func access(_ access: VoiceAccess) -> [VoiceEffect] {
    switch phase {
    case .arming:
      guard !audioRequested else { return [] }
      return apply(access)
    case .failed(.asking):
      if access == .notAsked {
        phase = .failed(.denied)
        return [.haptic(.error)]
      }
      return answered(access)
    case .failed(.denied), .failed(.restricted), .failed(.downloading), .failed(.downloadFailed), .failed(.unsupported):
      return answered(access)
    default:
      return []
    }
  }

  public mutating func audioStarted() -> [VoiceEffect] {
    guard phase == .arming, audioRequested else { return [] }
    phase = .listening
    guard entry == .handsFree else { return [] }
    return [.haptic(.impact), .listenForSilence(VoiceTiming.firstWordsGrace)]
  }

  public mutating func moved(distance: CGFloat) -> [VoiceEffect] {
    guard entry == .hold, isRecording else { return [] }
    let cancels = distance > VoiceTiming.cancelRadius
    guard cancels != releaseCancels else { return [] }
    releaseCancels = cancels
    return [.haptic(.selection)]
  }

  public mutating func heard(_ text: String, isFinal: Bool) -> [VoiceEffect] {
    guard phase == .listening || phase == .committing else { return [] }
    transcript = String(text.prefix(VoiceTiming.longestTranscript))
    heardFinal = isFinal
    if phase == .committing {
      return isFinal ? settle() : []
    }
    if entry == .handsFree, !transcript.trimmingCharacters(in: .whitespaces).isEmpty {
      return [.listenForSilence(VoiceTiming.silenceAfterWords)]
    }
    return []
  }

  public mutating func lifted(voiced: Bool) -> [VoiceEffect] {
    guard entry == .hold, isRecording else { return [] }
    if releaseCancels { return cancel() }
    let silent = transcript.trimmingCharacters(in: .whitespaces).isEmpty && !voiced
    if phase == .arming || silent {
      let stops: [VoiceEffect] = audioRequested ? [.cancelAudio] : []
      phase = .cancelled
      return stops + [.fold, .openMenu]
    }
    return finish()
  }

  public mutating func stop() -> [VoiceEffect] {
    switch phase {
    case .arming: cancel()
    case .listening: finish()
    default: []
    }
  }

  public mutating func interrupted() -> [VoiceEffect] {
    isActive ? cancel() : []
  }

  public mutating func silenceElapsed() -> [VoiceEffect] {
    guard phase == .listening, entry == .handsFree else { return [] }
    return finish()
  }

  public mutating func waitElapsed() -> [VoiceEffect] {
    guard phase == .committing else { return [] }
    return settle()
  }

  public mutating func cancel() -> [VoiceEffect] {
    switch phase {
    case .idle, .cancelled:
      return []
    case .arming, .listening, .committing:
      let stops: [VoiceEffect] = audioRequested ? [.cancelAudio] : []
      phase = .cancelled
      return stops + [.haptic(.thresholdDisarm), .fold]
    case .failed:
      phase = .cancelled
      return [.fold]
    }
  }

  public mutating func failed(_ issue: VoiceIssue) -> [VoiceEffect] {
    guard isActive else { return [] }
    phase = .failed(issue)
    return [.cancelAudio, .haptic(.error)]
  }

  private mutating func answered(_ access: VoiceAccess) -> [VoiceEffect] {
    if case .granted(.installed) = access, entry == .hold {
      phase = .failed(.holdAgain)
      return []
    }
    let before = phase
    let effects = apply(access)
    return phase == before ? [] : effects
  }

  private mutating func finish() -> [VoiceEffect] {
    phase = .committing
    releaseCancels = false
    if heardFinal { return [.finishAudio] + settle() }
    return [.finishAudio, .waitForWords(VoiceTiming.finishWait)]
  }

  private mutating func settle() -> [VoiceEffect] {
    let spoken = VoiceTranscript.query(from: transcript)
    guard !spoken.isEmpty else {
      if entry == .hold {
        phase = .cancelled
        return [.haptic(.thresholdDisarm), .fold]
      }
      phase = .failed(.nothingHeard)
      return [.haptic(.error)]
    }
    phase = .idle
    return [.haptic(.commit), .commit(spoken)]
  }

  private mutating func apply(_ access: VoiceAccess) -> [VoiceEffect] {
    switch access {
    case .notAsked:
      phase = .failed(.asking)
      return [.requestAccess]
    case .denied:
      phase = .failed(.denied)
      return [.haptic(.error)]
    case .restricted:
      phase = .failed(.restricted)
      return [.haptic(.error)]
    case .granted(.unsupported):
      phase = .failed(.unsupported)
      return [.haptic(.error)]
    case .granted(.downloadFailed):
      phase = .failed(.downloadFailed)
      return [.haptic(.error)]
    case .granted(.needsDownload):
      phase = .failed(.downloading)
      return [.download]
    case .granted(.installed):
      phase = .arming
      audioRequested = true
      return [.startAudio]
    }
  }
}

nonisolated public enum VoiceTranscript {
  public static func query(from transcript: String) -> String {
    var text = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
    while let last = text.last, ".?!".contains(last) { text.removeLast() }
    let joined = text.replacing(/\s+dot\s+/.ignoresCase(), with: ".")
    if !joined.contains(" "), joined.contains("."), !joined.hasPrefix("."), !joined.hasSuffix(".") {
      return SearchInput.typed(joined.lowercased())
    }
    return SearchInput.typed(text)
  }
}
