#if canImport(Speech)
import AVFoundation
import Speech

actor VoiceCapture {
  #if os(iOS)
  private struct SessionSnapshot {
    let category: AVAudioSession.Category
    let mode: AVAudioSession.Mode
    let options: AVAudioSession.CategoryOptions

    var wasPlaying: Bool { category != .ambient && category != .soloAmbient }
  }

  private var snapshot: SessionSnapshot?
  #endif

  private let level: VoiceLevel
  private let source: VoiceSource
  private let engine = AVAudioEngine()
  private var analyzer: SpeechAnalyzer?
  private var tap: VoiceTap?
  private var feeding: Task<Void, Never>?
  private var ended = false

  init(source: VoiceSource, level: VoiceLevel) {
    self.source = source
    self.level = level
  }

  func run(_ out: AsyncStream<VoiceSignal>.Continuation) async {
    defer { out.finish() }
    guard let made = await VoiceModule.make() else {
      out.yield(.failed(.unsupported))
      return
    }
    do {
      let natural = try await prepareSource()
      guard !ended, natural.sampleRate > 0,
        let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [made.module], considering: natural)
      else {
        stop()
        if !ended { out.yield(.failed(.microphone)) }
        return
      }
      let analyzer = SpeechAnalyzer(modules: [made.module])
      self.analyzer = analyzer
      try await analyzer.prepareToAnalyze(in: format)
      let (stream, input) = AsyncStream<AnalyzerInput>.makeStream()
      let tap = VoiceTap(from: natural, to: format, input: input, level: level)
      self.tap = tap
      guard !ended else { return }
      try startSource(natural: natural, tap: tap)
      try await analyzer.start(inputSequence: stream)
      out.yield(.started)
      try await transcribe(made, into: out)
    } catch {
      stop()
      if !ended { out.yield(.failed(.microphone)) }
    }
  }

  func finish() async {
    guard !ended else { return }
    ended = true
    stopAudio()
    do {
      try await analyzer?.finalizeAndFinishThroughEndOfInput()
    } catch {
      await analyzer?.cancelAndFinishNow()
    }
    restoreSession()
  }

  func cancel() async {
    guard !ended else { return }
    ended = true
    stopAudio()
    await analyzer?.cancelAndFinishNow()
    restoreSession()
  }

  private func prepareSource() async throws -> AVAudioFormat {
    switch source {
    case .microphone:
      try activateSession()
      return engine.inputNode.outputFormat(forBus: 0)
    case .file(let url):
      return try AVAudioFile(forReading: url).processingFormat
    }
  }

  private func startSource(natural: AVAudioFormat, tap: VoiceTap) throws {
    switch source {
    case .microphone:
      #if os(iOS)
        engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: natural, block: tap.block())
        engine.prepare()
        try engine.start()
      #else
        throw CocoaError(.featureUnsupported)
      #endif
    case .file(let url):
      let file = try AVAudioFile(forReading: url)
      feeding = Task { [weak self] in
        await Self.feed(file, into: tap)
        await self?.finish()
      }
    }
  }

  private static func feed(_ file: AVAudioFile, into tap: VoiceTap) async {
    let frames: AVAudioFrameCount = 4096
    while !Task.isCancelled, let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: frames) {
      do {
        try file.read(into: buffer, frameCount: frames)
      } catch {
        return
      }
      guard buffer.frameLength > 0 else { return }
      tap.consume(buffer)
    }
  }

  private func transcribe(_ made: VoiceModule, into out: AsyncStream<VoiceSignal>.Continuation) async throws {
    var settled = ""
    var pending = ""
    func publish(_ text: AttributedString, isFinal: Bool) {
      let piece = String(text.characters)
      if isFinal {
        settled += piece
        pending = ""
      } else {
        pending = piece
      }
      out.yield(.heard(settled + pending, isFinal: false))
    }
    switch made {
    case .speech(let module):
      for try await result in module.results { publish(result.text, isFinal: result.isFinal) }
    case .dictation(let module):
      for try await result in module.results { publish(result.text, isFinal: result.isFinal) }
    }
    out.yield(.heard(settled + pending, isFinal: true))
  }

  private func stopAudio() {
    feeding?.cancel()
    feeding = nil
    if engine.isRunning { engine.stop() }
    if case .microphone = source { engine.inputNode.removeTap(onBus: 0) }
    tap?.close()
    tap = nil
  }

  private func stop() {
    stopAudio()
    restoreSession()
  }

  #if os(iOS)
  private func activateSession() throws {
    let session = AVAudioSession.sharedInstance()
    snapshot = SessionSnapshot(category: session.category, mode: session.mode, options: session.categoryOptions)
    try session.setCategory(.playAndRecord, mode: .default, options: [.duckOthers, .defaultToSpeaker])
    try session.setAllowHapticsAndSystemSoundsDuringRecording(true)
    try session.setActive(true)
  }

  private func restoreSession() {
    guard let snapshot else { return }
    self.snapshot = nil
    let session = AVAudioSession.sharedInstance()
    do {
      try session.setCategory(snapshot.category, mode: snapshot.mode, options: snapshot.options)
      if !snapshot.wasPlaying { try session.setActive(false, options: .notifyOthersOnDeactivation) }
    } catch {
      return
    }
  }
  #else
  private func activateSession() throws {}
  private func restoreSession() {}
  #endif
}
#endif
