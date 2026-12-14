import Foundation

nonisolated enum VoiceCopy {
  static func status(for phase: VoicePhase, releaseCancels: Bool) -> String? {
    switch phase {
    case .idle, .cancelled, .committing:
      return nil
    case .arming, .listening:
      return releaseCancels ? String(localized: "Release to Cancel") : String(localized: "Listening")
    case .failed(let issue):
      return title(for: issue)
    }
  }

  static func title(for issue: VoiceIssue) -> String {
    switch issue {
    case .asking: String(localized: "Allow Microphone")
    case .denied: String(localized: "Microphone Is Off")
    case .restricted: String(localized: "Microphone Restricted")
    case .downloading: String(localized: "Downloading Speech")
    case .downloadFailed: String(localized: "Couldn’t Download Speech")
    case .unsupported: String(localized: "Not Available in Your Language")
    case .holdAgain: String(localized: "Hold + to Speak")
    case .nothingHeard: String(localized: "Didn’t Catch That")
    case .microphone: String(localized: "Microphone Unavailable")
    }
  }

  static func symbol(for phase: VoicePhase, releaseCancels: Bool) -> String {
    switch phase {
    case .arming, .listening, .committing, .idle, .cancelled:
      return releaseCancels ? "xmark" : "waveform"
    case .failed(.denied), .failed(.restricted), .failed(.unsupported), .failed(.microphone):
      return "mic.slash"
    case .failed(.downloading), .failed(.downloadFailed):
      return "arrow.down.circle"
    case .failed(.asking), .failed(.holdAgain), .failed(.nothingHeard):
      return "mic"
    }
  }
}
