import ArdiaCoreKit
import ArdiaRuntime
import ArdiaShell
import Foundation
import Synchronization
import Testing

@Suite("Opening a damaged, newer or locked store", .timeLimit(.minutes(1)))
struct CoreRecoveryTests {
  final class Attempts: Sendable {
    let failures: Mutex<[ArdiaShell.StorageCode]>
    let count = Mutex(0)
    let unlocks = Mutex(0)

    init(_ failures: [ArdiaShell.StorageCode]) {
      self.failures = Mutex(failures)
    }

    func opener() -> CoreRuntime.Opener {
      { config in
        self.count.withLock { $0 += 1 }
        if let code = self.failures.withLock({ $0.isEmpty ? nil : $0.removeFirst() }) {
          throw ArdiaShell.CoreError.storage(code: code)
        }
        return try await CoreClient.open(config)
      }
    }

    func unlocked() -> @Sendable () async -> Void {
      { self.unlocks.withLock { $0 += 1 } }
    }
  }

  @Test("A locked store waits for the unlock, then opens")
  func lockedWaitsForUnlock() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let attempts = Attempts([.protectedDataUnavailable])
    let runtime = CoreRuntime(flushDelay: .milliseconds(5), rulesCacheFile: scratch.rulesCache, opener: attempts.opener(), recover: nil, unlocked: attempts.unlocked())
    let report = await runtime.open(paths: scratch.paths)
    #expect(report.phase == .open)
    #expect(attempts.count.withLock { $0 } == 2)
    #expect(attempts.unlocks.withLock { $0 } == 1)
    #expect(runtime.problem == nil)
    await runtime.close()
  }

  @Test("A caller that stops waiting for a locked store gets nothing, and the store still opens")
  func cancelledWaiterLetsGo() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let attempts = Attempts([.protectedDataUnavailable])
    let (unlock, unlocking) = AsyncStream.makeStream(of: Void.self)
    let runtime = CoreRuntime(
      flushDelay: .milliseconds(5), rulesCacheFile: scratch.rulesCache, opener: attempts.opener(), recover: nil,
      unlocked: { for await _ in unlock { return } })
    var events = runtime.events().makeAsyncIterator()
    let opening = Task { await runtime.open(paths: scratch.paths) }
    #expect(await events.next() == .storageProblem(code: .protectedDataUnavailable))
    let waiter = Task { await runtime.openedClient() }
    waiter.cancel()
    #expect(await waiter.value == nil)
    unlocking.yield()
    #expect(await opening.value.phase == .open)
    #expect(await runtime.openedClient() != nil)
    await runtime.close()
  }

  @Test("A store from a newer Ardia fails once and tells late listeners why")
  func newerSchemaIsReported() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let attempts = Attempts([.newerSchema, .newerSchema])
    let runtime = CoreRuntime(flushDelay: .milliseconds(5), rulesCacheFile: scratch.rulesCache, opener: attempts.opener(), recover: nil, unlocked: attempts.unlocked())
    let report = await runtime.open(paths: scratch.paths)
    #expect(report.phase == .failed(.storage(code: .newerSchema)))
    #expect(attempts.count.withLock { $0 } == 1)
    #expect(runtime.problem == .newerSchema)
    var events = runtime.events().makeAsyncIterator()
    #expect(await events.next() == .storageProblem(code: .newerSchema))
    await runtime.close()
  }

  @Test("A damaged store is set aside and reopened once")
  func corruptRecoversOnce() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let attempts = Attempts([.corrupt])
    let recoveries = Mutex(0)
    let runtime = CoreRuntime(
      flushDelay: .milliseconds(5), rulesCacheFile: scratch.rulesCache, opener: attempts.opener(),
      recover: { config in
        recoveries.withLock { $0 += 1 }
        return try await CoreClient.open(config)
      },
      unlocked: attempts.unlocked()
    )
    let report = await runtime.open(paths: scratch.paths)
    #expect(report.phase == .open)
    #expect(recoveries.withLock { $0 } == 1)
    await runtime.close()
  }

  @Test("A damaged store that can't be recovered fails without looping")
  func corruptWithoutRecoveryFails() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let attempts = Attempts([.corrupt, .corrupt, .corrupt])
    let runtime = CoreRuntime(
      flushDelay: .milliseconds(5), rulesCacheFile: scratch.rulesCache, opener: attempts.opener(),
      recover: { _ in throw ArdiaShell.CoreError.storage(code: .corrupt) },
      unlocked: attempts.unlocked()
    )
    let report = await runtime.open(paths: scratch.paths)
    #expect(report.phase == .failed(.storage(code: .corrupt)))
    #expect(attempts.count.withLock { $0 } == 1)
    #expect(runtime.problem == .corrupt)
    await runtime.close()
  }
}
