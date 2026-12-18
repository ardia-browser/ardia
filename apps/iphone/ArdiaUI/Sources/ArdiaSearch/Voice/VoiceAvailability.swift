#if os(iOS)
import AVFoundation
#endif

public enum VoiceAvailability {
  public static var isAvailable: Bool {
    #if os(iOS)
    AVAudioSession.sharedInstance().isInputAvailable
    #else
    false
    #endif
  }
}
