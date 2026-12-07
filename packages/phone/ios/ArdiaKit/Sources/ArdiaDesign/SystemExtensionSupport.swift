#if canImport(UIKit)
  import ObjectiveC
  import UIKit

  @MainActor
  public enum ContainingApp {
    public static func open(_ url: URL, from responder: UIResponder, done: @escaping @MainActor (Bool) -> Void) {
      let selector = NSSelectorFromString("openURL:options:completionHandler:")
      var current: UIResponder? = responder
      while let candidate = current {
        if let application = candidate as? UIApplication,
          let method = class_getInstanceMethod(type(of: application), selector)
        {
          typealias Completion = @convention(block) (Bool) -> Void
          typealias OpenURL = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, Completion?) -> Void
          let open = unsafeBitCast(method_getImplementation(method), to: OpenURL.self)
          let completion: Completion = { handed in
            Task { @MainActor in done(handed) }
          }
          open(application, selector, url as NSURL, NSDictionary(), completion)
          return
        }
        current = candidate.next
      }
      done(false)
    }
  }
#endif
