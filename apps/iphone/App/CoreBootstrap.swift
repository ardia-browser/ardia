import ArdiaShell
import Foundation

enum CoreBootstrap {
  static func services() -> any CoreServices {
    PreviewCoreServices.demo()
  }
}
