import ArdiaDesign
import ArdiaShell
import Foundation
import Testing
@testable import ArdiaSearch

@Suite struct VoiceMachineTests {
  private func listening(_ entry: VoiceEntry) -> VoiceMachine {
    var machine = VoiceMachine()
    _ = machine.arm(entry)
    _ = machine.access(.granted(.installed))
    _ = machine.audioStarted()
    return machine
  }

  @Test func `a hold arms, listens once audio starts and searches what it heard on release`() {
    var machine = VoiceMachine()
    #expect(machine.arm(.hold) == [.checkAccess])
    #expect(machine.phase == .arming)
    #expect(machine.access(.granted(.installed)) == [.startAudio])
    #expect(machine.phase == .arming)
    #expect(machine.audioStarted().isEmpty)
    #expect(machine.phase == .listening)
    #expect(machine.heard("Apple dot com", isFinal: false).isEmpty)
    #expect(machine.lifted(voiced: true) == [.finishAudio, .waitForWords(VoiceTiming.finishWait)])
    #expect(machine.phase == .committing)
    #expect(machine.heard("Apple dot com.", isFinal: true) == [.haptic(.commit), .commit("apple.com")])
    #expect(machine.phase == .idle)
  }

  @Test func `a silent hold folds back and opens the + menu instead of searching`() {
    var machine = listening(.hold)
    #expect(machine.lifted(voiced: false) == [.cancelAudio, .fold, .openMenu])
    #expect(machine.phase == .cancelled)
  }

  @Test func `lifting before access is known opens the menu and the late answer starts nothing`() {
    var machine = VoiceMachine()
    _ = machine.arm(.hold)
    #expect(machine.lifted(voiced: false) == [.fold, .openMenu])
    #expect(machine.access(.granted(.installed)).isEmpty)
    #expect(machine.phase == .cancelled)
  }

  @Test func `a voice heard without words yet still waits for them on release`() {
    var machine = listening(.hold)
    #expect(machine.lifted(voiced: true) == [.finishAudio, .waitForWords(VoiceTiming.finishWait)])
    #expect(machine.waitElapsed() == [.haptic(.thresholdDisarm), .fold])
  }

  @Test func `sliding past the cancel radius arms cancel once and sliding back disarms it`() {
    var machine = listening(.hold)
    #expect(machine.moved(distance: 40).isEmpty)
    #expect(machine.moved(distance: 80) == [.haptic(.selection)])
    #expect(machine.moved(distance: 120).isEmpty)
    #expect(machine.releaseCancels)
    #expect(machine.moved(distance: 30) == [.haptic(.selection)])
    #expect(!machine.releaseCancels)
    _ = machine.moved(distance: 90)
    _ = machine.heard("weather", isFinal: false)
    #expect(machine.lifted(voiced: true) == [.cancelAudio, .haptic(.thresholdDisarm), .fold])
  }

  @Test func `the finish wait settles on the last words heard when no final result arrives`() {
    var machine = listening(.hold)
    _ = machine.heard("swift testing", isFinal: false)
    _ = machine.lifted(voiced: false)
    #expect(machine.waitElapsed() == [.haptic(.commit), .commit("swift testing")])
  }

  @Test(arguments: [(VoiceEntry.hold, VoicePhase.cancelled), (.handsFree, .failed(.nothingHeard))])
  func `hearing nothing folds a hold and explains hands free`(entry: VoiceEntry, ending: VoicePhase) {
    var machine = listening(entry)
    _ = machine.heard("  ", isFinal: false)
    _ = entry == .hold ? machine.lifted(voiced: true) : machine.stop()
    let effects = machine.waitElapsed()
    #expect(machine.phase == ending)
    #expect(effects.contains(.haptic(entry == .hold ? .thresholdDisarm : .error)))
    #expect(!effects.contains { if case .commit = $0 { true } else { false } })
  }

  @Test func `hands free listens for words then stops after a pause`() {
    var machine = VoiceMachine()
    _ = machine.arm(.handsFree)
    _ = machine.access(.granted(.installed))
    #expect(machine.audioStarted() == [.haptic(.impact), .listenForSilence(VoiceTiming.firstWordsGrace)])
    #expect(machine.heard("rust", isFinal: false) == [.listenForSilence(VoiceTiming.silenceAfterWords)])
    #expect(machine.lifted(voiced: true).isEmpty)
    #expect(machine.silenceElapsed() == [.finishAudio, .waitForWords(VoiceTiming.finishWait)])
  }

  @Test func `an audio failure while listening stops the microphone and reports it`() {
    var machine = listening(.hold)
    #expect(machine.failed(.microphone) == [.cancelAudio, .haptic(.error)])
    #expect(machine.phase == .failed(.microphone))
    #expect(machine.failed(.microphone).isEmpty)
  }

  @Test func `cancelling an explanation folds without touching audio`() {
    var machine = VoiceMachine()
    _ = machine.arm(.hold)
    _ = machine.access(.denied)
    #expect(machine.lifted(voiced: false).isEmpty)
    #expect(machine.interrupted().isEmpty)
    #expect(machine.phase == .failed(.denied))
    #expect(machine.cancel() == [.fold])
  }

  @Test func `the transcript is capped`() {
    var machine = listening(.hold)
    _ = machine.heard(String(repeating: "a", count: VoiceTiming.longestTranscript + 50), isFinal: false)
    #expect(machine.transcript.count == VoiceTiming.longestTranscript)
  }
}

@Suite struct VoicePermissionTests {
  @Test(arguments: [
    (MicrophoneAuthorization.notDetermined, VoiceModelState.installed, VoiceAccess.notAsked),
    (.restricted, .installed, .restricted),
    (.denied, .needsDownload, .denied),
    (.authorized, .installed, .granted(.installed)),
    (.authorized, .needsDownload, .granted(.needsDownload)),
    (.authorized, .unsupported, .granted(.unsupported)),
  ])
  func `microphone and model state map to access`(microphone: MicrophoneAuthorization, model: VoiceModelState, access: VoiceAccess) {
    #expect(VoiceAccess.from(microphone: microphone, model: model) == access)
  }

  @Test(arguments: [
    (VoiceAccess.notAsked, VoicePhase.failed(.asking), [VoiceEffect.requestAccess]),
    (.denied, .failed(.denied), [.haptic(.error)]),
    (.restricted, .failed(.restricted), [.haptic(.error)]),
    (.granted(.unsupported), .failed(.unsupported), [.haptic(.error)]),
    (.granted(.needsDownload), .failed(.downloading), [.download]),
    (.granted(.downloadFailed), .failed(.downloadFailed), [.haptic(.error)]),
    (.granted(.installed), .arming, [.startAudio]),
  ])
  func `each access state leads to its own phase`(access: VoiceAccess, phase: VoicePhase, effects: [VoiceEffect]) {
    var machine = VoiceMachine()
    _ = machine.arm(.hold)
    #expect(machine.access(access) == effects)
    #expect(machine.phase == phase)
  }

  @Test func `a first hold asks in place then says to hold again`() {
    var machine = VoiceMachine()
    _ = machine.arm(.hold)
    _ = machine.access(.notAsked)
    #expect(machine.access(.granted(.installed)).isEmpty)
    #expect(machine.phase == .failed(.holdAgain))
  }

  @Test func `dismissing the system prompt without an answer counts as off`() {
    var machine = VoiceMachine()
    _ = machine.arm(.handsFree)
    _ = machine.access(.notAsked)
    #expect(machine.access(.notAsked) == [.haptic(.error)])
    #expect(machine.phase == .failed(.denied))
  }

  @Test(arguments: [(VoiceEntry.hold, VoicePhase.failed(.holdAgain), [VoiceEffect]()), (.handsFree, .arming, [.startAudio])])
  func `access granted later in Settings recovers without a relaunch`(entry: VoiceEntry, phase: VoicePhase, effects: [VoiceEffect]) {
    var machine = VoiceMachine()
    _ = machine.arm(entry)
    _ = machine.access(.denied)
    #expect(machine.access(.denied).isEmpty)
    #expect(machine.access(.granted(.installed)) == effects)
    #expect(machine.phase == phase)
  }

  @Test func `a download that fails offline can be retried from the field`() {
    var machine = VoiceMachine()
    _ = machine.arm(.hold)
    _ = machine.access(.granted(.needsDownload))
    #expect(machine.access(.granted(.downloadFailed)) == [.haptic(.error)])
    #expect(machine.phase == .failed(.downloadFailed))
    #expect(machine.arm(.handsFree) == [.checkAccess])
    #expect(machine.access(.granted(.needsDownload)) == [.download])
  }

  @Test func `a finished download leads hands free straight into listening`() {
    var machine = VoiceMachine()
    _ = machine.arm(.handsFree)
    _ = machine.access(.granted(.needsDownload))
    #expect(machine.access(.granted(.installed)) == [.startAudio])
    #expect(machine.audioStarted().first == .haptic(.impact))
  }
}

@Suite struct VoiceTranscriptTests {
  @Test(arguments: [
    ("Apple dot com.", "apple.com"),
    ("news dot ycombinator dot com", "news.ycombinator.com"),
    ("What time is it in Tokyo?", "What time is it in Tokyo"),
    ("  Weather!  ", "Weather"),
    ("dot com", "dot com"),
    ("...", ""),
  ])
  func `spoken words become a query or an address`(spoken: String, query: String) {
    #expect(VoiceTranscript.query(from: spoken) == query)
  }
}
