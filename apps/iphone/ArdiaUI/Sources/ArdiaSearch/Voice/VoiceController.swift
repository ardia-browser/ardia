import ArdiaDesign
import ArdiaShell
import Foundation
import Observation

@Observable
final class VoiceController {
  private(set) var machine = VoiceMachine()
  private(set) var downloadProgress: Double?
  @ObservationIgnored let engine: any VoiceEngine
  @ObservationIgnored private let haptics: Haptics
  @ObservationIgnored private var wait: Task<Void, Never>?
  @ObservationIgnored private var silence: Task<Void, Never>?
  @ObservationIgnored private var checking: Task<Void, Never>?
  @ObservationIgnored var onHeard: (String) -> Void = { _ in }
  @ObservationIgnored var onCommit: (String) -> Void = { _ in }
  @ObservationIgnored var onFold: (_ openMenu: Bool) -> Void = { _ in }

  init(engine: any VoiceEngine, haptics: Haptics) {
    self.engine = engine
    self.haptics = haptics
  }

  var phase: VoicePhase { machine.phase }

  func arm(_ entry: VoiceEntry) {
    engine.level.reset()
    downloadProgress = nil
    perform(machine.arm(entry))
  }

  func hold(_ event: VoiceHoldEvent) {
    switch event {
    case .moved(let distance): perform(machine.moved(distance: distance))
    case .lifted: perform(machine.lifted(voiced: engine.level.peak >= VoiceTiming.voicedLevel))
    case .interrupted: perform(machine.interrupted())
    }
  }

  func stop() {
    perform(machine.stop())
  }

  func cancel() {
    perform(machine.cancel())
  }

  func end() {
    clearTimers()
    checking?.cancel()
    engine.cancel()
    machine = VoiceMachine()
  }

  func recheckAccess() {
    guard case .failed(let issue) = phase, issue != .asking, issue != .downloading else { return }
    check()
  }

  private func check() {
    checking?.cancel()
    checking = Task { [weak self, engine] in
      let access = await engine.access()
      guard !Task.isCancelled, let self else { return }
      perform(machine.access(access))
    }
  }

  private func perform(_ effects: [VoiceEffect]) {
    var folds = false
    var opensMenu = false
    for effect in effects {
      switch effect {
      case .checkAccess:
        check()
      case .requestAccess:
        checking?.cancel()
        checking = Task { [weak self, engine] in
          let access = await engine.requestAccess()
          guard !Task.isCancelled, let self else { return }
          perform(machine.access(access))
        }
      case .download:
        checking?.cancel()
        downloadProgress = 0
        checking = Task { [weak self, engine] in
          let access = await engine.download { [weak self] fraction in
            Task { @MainActor in
              if self?.downloadProgress != nil { self?.downloadProgress = fraction }
            }
          }
          guard !Task.isCancelled, let self else { return }
          downloadProgress = nil
          perform(machine.access(access))
        }
      case .startAudio:
        engine.start { [weak self] signal in self?.receive(signal) }
      case .finishAudio:
        clearTimers()
        engine.finish()
      case .cancelAudio:
        clearTimers()
        engine.cancel()
      case .waitForWords(let delay):
        wait?.cancel()
        wait = after(delay) { $0.perform($0.machine.waitElapsed()) }
      case .listenForSilence(let delay):
        silence?.cancel()
        silence = after(delay) { $0.perform($0.machine.silenceElapsed()) }
      case .haptic(let event):
        haptics.play(event)
      case .commit(let text):
        clearTimers()
        onCommit(text)
      case .fold:
        clearTimers()
        folds = true
      case .openMenu:
        opensMenu = true
      }
    }
    if folds { onFold(opensMenu) }
  }

  private func receive(_ signal: VoiceSignal) {
    switch signal {
    case .started:
      perform(machine.audioStarted())
    case .heard(let text, let isFinal):
      let before = machine.transcript
      perform(machine.heard(text, isFinal: isFinal))
      if machine.transcript != before, machine.isActive { onHeard(machine.transcript) }
    case .failed(let issue):
      perform(machine.failed(issue))
    case .interrupted:
      perform(machine.interrupted())
    }
  }

  private func after(_ delay: Duration, _ body: @escaping (VoiceController) -> Void) -> Task<Void, Never> {
    Task { [weak self] in
      try? await Task.sleep(for: delay)
      guard !Task.isCancelled, let self else { return }
      body(self)
    }
  }

  private func clearTimers() {
    wait?.cancel()
    silence?.cancel()
    wait = nil
    silence = nil
  }
}
