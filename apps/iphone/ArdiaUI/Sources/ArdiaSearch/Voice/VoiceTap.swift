#if canImport(Speech)
import AVFoundation
import Speech
import Synchronization

nonisolated final class VoiceTap: Sendable {
  private struct Conversion {
    let converter: AVAudioConverter?
    let target: AVAudioFormat
  }

  private let conversion: Mutex<Conversion>
  private let input: AsyncStream<AnalyzerInput>.Continuation
  private let level: VoiceLevel

  init(from source: AVAudioFormat, to target: AVAudioFormat, input: AsyncStream<AnalyzerInput>.Continuation, level: VoiceLevel) {
    let converter = source == target ? nil : AVAudioConverter(from: source, to: target)
    converter?.primeMethod = .none
    conversion = Mutex(Conversion(converter: converter, target: target))
    self.input = input
    self.level = level
  }

  func block() -> (AVAudioPCMBuffer, AVAudioTime) -> Void {
    { [self] buffer, _ in consume(buffer) }
  }

  func close() {
    input.finish()
    level.set(0)
  }

  func consume(_ buffer: AVAudioPCMBuffer) {
    level.set(Self.loudness(of: buffer))
    let converted = conversion.withLock { state -> AnalyzerInput? in
      guard let converter = state.converter else { return AnalyzerInput(buffer: buffer) }
      let ratio = state.target.sampleRate / buffer.format.sampleRate
      let capacity = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 1
      guard let output = AVAudioPCMBuffer(pcmFormat: state.target, frameCapacity: capacity) else { return nil }
      var supplied = false
      var failure: NSError?
      let status = converter.convert(to: output, error: &failure) { _, inputStatus in
        guard !supplied else {
          inputStatus.pointee = .noDataNow
          return nil
        }
        supplied = true
        inputStatus.pointee = .haveData
        return buffer
      }
      guard status != .error, output.frameLength > 0 else { return nil }
      return AnalyzerInput(buffer: output)
    }
    if let converted { input.yield(converted) }
  }

  private static func loudness(of buffer: AVAudioPCMBuffer) -> Float {
    guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
    let count = Int(buffer.frameLength)
    var sum: Float = 0
    for index in 0..<count { sum += samples[index] * samples[index] }
    let rms = (sum / Float(count)).squareRoot()
    let decibels = 20 * log10(max(rms, 0.000_01))
    return min(max((decibels + 50) / 45, 0), 1)
  }
}
#endif
