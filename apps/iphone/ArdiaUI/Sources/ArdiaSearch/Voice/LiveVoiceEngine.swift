#if os(iOS)
import AVFoundation
import UIKit

public final class LiveVoiceEngine: VoiceEngine {
  public let level = VoiceLevel()
  private let source: VoiceSource
  private var capture: VoiceCapture?
  private var listening: Task<Void, Never>?
  private var observers: [any NSObjectProtocol] = []
  private var onSignal: ((VoiceSignal) -> Void)?

  public init(source: VoiceSource = .microphone) {
    self.source = source
  }

  isolated deinit {
    stopObserving()
  }

  public func access() async -> VoiceAccess {
    let microphone = Self.microphone
    guard microphone == .authorized else { return .from(microphone: microphone, model: .installed) }
    return .from(microphone: microphone, model: await VoiceModule.state())
  }

  public func requestAccess() async -> VoiceAccess {
    _ = await AVCaptureDevice.requestAccess(for: .audio)
    return await access()
  }

  public func download(progress: @escaping @Sendable (Double) -> Void) async -> VoiceAccess {
    let state = await VoiceModule.install(progress: progress)
    guard state == .installed else { return .granted(state) }
    return await access()
  }

  public func start(_ signal: @escaping (VoiceSignal) -> Void) {
    cancel()
    guard source != .microphone || UIApplication.shared.applicationState == .active else {
      signal(.interrupted)
      return
    }
    let capture = VoiceCapture(source: source, level: level)
    self.capture = capture
    onSignal = signal
    let (events, out) = AsyncStream<VoiceSignal>.makeStream()
    listening = Task {
      async let run: Void = capture.run(out)
      for await event in events {
        guard !Task.isCancelled else { break }
        signal(event)
      }
      await run
    }
    let center = NotificationCenter.default
    let names = [AVAudioSession.interruptionNotification, UIApplication.willResignActiveNotification]
    observers = names.map { name in
      center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
        MainActor.assumeIsolated { self?.interrupted() }
      }
    }
  }

  public func finish() {
    guard let capture else { return }
    stopObserving()
    Task { await capture.finish() }
  }

  public func cancel() {
    stopObserving()
    listening?.cancel()
    listening = nil
    onSignal = nil
    guard let capture else { return }
    self.capture = nil
    Task { await capture.cancel() }
  }

  private func interrupted() {
    guard capture != nil else { return }
    onSignal?(.interrupted)
  }

  private func stopObserving() {
    observers.forEach(NotificationCenter.default.removeObserver)
    observers = []
  }

  static var microphone: MicrophoneAuthorization {
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .notDetermined: .notDetermined
    case .restricted: .restricted
    case .denied: .denied
    case .authorized: .authorized
    @unknown default: .denied
    }
  }
}
#endif
