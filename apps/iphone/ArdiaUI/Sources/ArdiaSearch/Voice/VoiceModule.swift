#if canImport(Speech)
import Foundation
import Speech

nonisolated enum VoiceModule: Sendable {
  case speech(SpeechTranscriber)
  case dictation(DictationTranscriber)

  var module: any SpeechModule {
    switch self {
    case .speech(let module): module
    case .dictation(let module): module
    }
  }

  static func make(locale: Locale = .current) async -> VoiceModule? {
    if SpeechTranscriber.isAvailable, let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale) {
      return .speech(SpeechTranscriber(locale: supported, preset: .progressiveTranscription))
    }
    if let supported = await DictationTranscriber.supportedLocale(equivalentTo: locale) {
      return .dictation(DictationTranscriber(locale: supported, preset: .progressiveShortDictation))
    }
    return nil
  }

  static func state() async -> VoiceModelState {
    guard let made = await make() else { return .unsupported }
    switch await AssetInventory.status(forModules: [made.module]) {
    case .installed: return .installed
    case .supported, .downloading: return .needsDownload
    case .unsupported: return .unsupported
    @unknown default: return .unsupported
    }
  }

  static func install(progress: @escaping @Sendable (Double) -> Void) async -> VoiceModelState {
    guard let made = await make() else { return .unsupported }
    do {
      guard let request = try await AssetInventory.assetInstallationRequest(supporting: [made.module]) else { return .installed }
      let watch = request.progress.observe(\.fractionCompleted, options: [.initial, .new]) { observed, _ in
        progress(observed.fractionCompleted)
      }
      defer { watch.invalidate() }
      try await request.downloadAndInstall()
      return await state() == .installed ? .installed : .downloadFailed
    } catch {
      return .downloadFailed
    }
  }
}
#endif
