enum PageReveal {
  static func wait(
    forFrames: (@escaping @Sendable () -> Void) -> Void,
    timeout: @escaping @MainActor () async -> Void = { try? await Task.sleep(for: .milliseconds(600)) }
  ) async {
    let (signal, completion) = AsyncStream<Void>.makeStream()
    forFrames { completion.finish() }
    let deadline = Task {
      await timeout()
      completion.finish()
    }
    defer { deadline.cancel() }
    for await _ in signal {}
  }
}
