import ArdiaDesign
import ArdiaShell
import Foundation
import Testing
@testable import ArdiaSearch

@MainActor
private final class StubEngine: VoiceEngine {
  let level = VoiceLevel()
  var granted: VoiceAccess = .granted(.installed)
  var answer: VoiceAccess = .granted(.installed)
  var downloaded: VoiceAccess = .granted(.installed)
  private(set) var calls: [String] = []
  private var signal: ((VoiceSignal) -> Void)?

  func access() async -> VoiceAccess { granted }

  func requestAccess() async -> VoiceAccess {
    calls.append("request")
    granted = answer
    return answer
  }

  func download(progress: @escaping @Sendable (Double) -> Void) async -> VoiceAccess {
    calls.append("download")
    progress(0.5)
    return downloaded
  }

  func start(_ signal: @escaping (VoiceSignal) -> Void) {
    calls.append("start")
    self.signal = signal
  }

  func finish() { calls.append("finish") }
  func cancel() { calls.append("cancel") }

  func send(_ value: VoiceSignal) { signal?(value) }
}

@MainActor
struct VoiceControllerTests {
  private let engine = StubEngine()
  private let controller: VoiceController

  init() {
    controller = VoiceController(engine: engine, haptics: Haptics())
  }

  private func settle(until done: () -> Bool) async {
    for _ in 0..<200 where !done() { await Task.yield() }
  }

  @Test func `a hold that speaks searches the words after release`() async {
    var committed: [String] = []
    var folds: [Bool] = []
    controller.onCommit = { committed.append($0) }
    controller.onFold = { folds.append($0) }
    controller.arm(.hold)
    await settle { engine.calls.contains("start") }
    engine.send(.started)
    engine.level.set(0.8)
    engine.send(.heard("Weather in Paris", isFinal: false))
    controller.hold(.lifted)
    engine.send(.heard("Weather in Paris.", isFinal: true))
    #expect(committed == ["Weather in Paris"])
    #expect(folds.isEmpty)
    #expect(engine.calls == ["start", "finish"])
  }

  @Test func `a silent hold stops the microphone and asks for the menu`() async {
    var folds: [Bool] = []
    controller.onFold = { folds.append($0) }
    controller.arm(.hold)
    await settle { engine.calls.contains("start") }
    engine.send(.started)
    engine.level.set(0.1)
    controller.hold(.lifted)
    #expect(folds == [true])
    #expect(engine.calls == ["start", "cancel"])
  }

  @Test func `a first hold asks for the microphone and never records on the same touch`() async {
    engine.granted = .notAsked
    controller.arm(.hold)
    await settle { controller.phase == .failed(.holdAgain) }
    #expect(controller.phase == .failed(.holdAgain))
    #expect(engine.calls == ["request"])
  }

  @Test func `a missing speech model downloads with progress then listens hands free`() async {
    engine.granted = .granted(.needsDownload)
    controller.arm(.handsFree)
    await settle { engine.calls.contains("start") }
    #expect(engine.calls == ["download", "start"])
    #expect(controller.downloadProgress == nil)
  }
}
