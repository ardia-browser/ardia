nonisolated public struct VoiceScript: Hashable, Sendable {
  public enum Access: String, Hashable, Sendable {
    case granted
    case notAsked
    case denied
    case restricted
    case download
    case unsupported
    case offline
  }

  public var words: [String]
  public var access: Access
  public var answer: Access

  public init(words: [String], access: Access = .granted, answer: Access = .granted) {
    self.words = words
    self.access = access
    self.answer = answer
  }
}
