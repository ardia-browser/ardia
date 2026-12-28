import Foundation
#if os(iOS)
import PassKit
#endif

nonisolated public enum WalletPass {
  public static let largestFile = 32 * 1024 * 1024

  public static func matches(name: String, mimeType: String?) -> Bool {
    mimeType?.lowercased() == "application/vnd.apple.pkpass" || (name as NSString).pathExtension.lowercased() == "pkpass"
  }

  static func fits(_ size: Int) -> Bool {
    size <= largestFile
  }

  #if os(iOS)
  @MainActor static func sheet(for file: URL) -> PKAddPassesViewController? {
    guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, fits(size),
      let handle = try? FileHandle(forReadingFrom: file)
    else { return nil }
    defer { try? handle.close() }
    guard let data = try? handle.read(upToCount: largestFile + 1), fits(data.count),
      let pass = try? PKPass(data: data)
    else { return nil }
    return PKAddPassesViewController(pass: pass)
  }
  #endif
}
