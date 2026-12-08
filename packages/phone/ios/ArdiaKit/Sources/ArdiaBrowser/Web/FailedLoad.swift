import Foundation

enum FailedLoad {
  static func address(of error: NSError, provisional: Bool, committed: URL?) -> URL? {
    if provisional, let failing = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL { return failing }
    return committed
  }
}
