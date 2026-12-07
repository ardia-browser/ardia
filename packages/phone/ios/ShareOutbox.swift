import ArdiaDesign
import ArdiaSync
import BackgroundTasks
import Foundation
import UIKit
import UserNotifications

@MainActor
final class ShareOutbox {
  static let processingIdentifier = "com.ardia.browser.ios.share-outbox"
  static let syncWait: Duration = .seconds(20)
  static let notificationCategory = "ardia.share.failed"

  private let host: () -> PhoneSyncHost
  private var draining = false
  private var drainAgain = false
  private var signalObserved = false

  init(host: @escaping () -> PhoneSyncHost) {
    self.host = host
  }

  func observeSignal() {
    guard !signalObserved else { return }
    signalObserved = true
    let observer = Unmanaged.passUnretained(self).toOpaque()
    CFNotificationCenterAddObserver(CFNotificationCenterGetDarwinNotifyCenter(), observer, { _, _, _, _, _ in
      DispatchQueue.main.async {
        MainActor.assumeIsolated { Task { await PhoneSyncHost.shared.drainOutbox() } }
      }
    }, SystemStore.outboxSignal as CFString, nil, .deliverImmediately)
  }

  static func registerProcessingTask() {
    BGTaskScheduler.shared.register(forTaskWithIdentifier: processingIdentifier, using: .main) { task in
      MainActor.assumeIsolated {
        let work = Task { @MainActor in await PhoneSyncHost.shared.drainOutboxInBackground() }
        task.expirationHandler = { work.cancel() }
        Task { @MainActor in
          let delivered = await work.value
          if !delivered { ShareOutbox.scheduleProcessingIfNeeded() }
          task.setTaskCompleted(success: delivered)
        }
      }
    }
  }

  static func scheduleProcessingIfNeeded() {
    guard let store = SystemStore.shared, store.hasPendingSends else { return }
    let request = BGProcessingTaskRequest(identifier: processingIdentifier)
    request.requiresNetworkConnectivity = true
    request.requiresExternalPower = false
    try? BGTaskScheduler.shared.submit(request)
  }

  @discardableResult
  func drain() async -> Bool {
    guard let store = SystemStore.shared else { return false }
    if draining {
      drainAgain = true
      return false
    }
    draining = true
    defer { draining = false }
    var sentAny = false
    repeat {
      drainAgain = false
      let sends = store.pendingInbox().filter { $0.device != nil }
      guard !sends.isEmpty else { break }
      await waitForSync(sends)
      for item in sends where !Task.isCancelled && store.contains(item.id) {
        if await deliver(item, store: store) { sentAny = true }
      }
    } while drainAgain && !Task.isCancelled
    return sentAny
  }

  private func deliver(_ item: SystemInboxItem, store: SystemStore) async -> Bool {
    let host = host()
    let service = host.service
    switch ShareDelivery.decide(item, facts: facts(service, isDemo: host.isDemo), now: .now) {
    case .wait:
      return false
    case .fail(let failure):
      fail(item, failure, store: store)
      return false
    case .send(let url, let deviceId, let spaceId):
      guard let device = service.snapshot.devices.first(where: { $0.id == deviceId }) ?? demoDevice(item, isDemo: host.isDemo) else { return false }
      if await service.send(url: url, title: item.title, to: device, profileSyncId: spaceId, key: item.id) {
        store.removeFromInbox(item.id)
        return true
      }
      let next = ShareDelivery.afterFailedSend(item)
      if let failure = next.failure {
        fail(next, failure, store: store)
      } else {
        store.update(next)
      }
      return false
    }
  }

  private func fail(_ item: SystemInboxItem, _ failure: ShareSendFailure, store: SystemStore) {
    var next = item
    next.failure = failure
    if ShareDelivery.needsSurfacing(item) {
      surface(next, failure)
      next.surfaced = true
    }
    if failure.removesItem {
      store.removeFromInbox(item.id)
    } else {
      store.update(next)
    }
  }

  private func surface(_ item: SystemInboxItem, _ failure: ShareSendFailure) {
    let deviceName = item.device?.name ?? String(localized: "Your Mac")
    NSLog("ARDIA_SHARE_OUTBOX surfaced failure=%@", failure.rawValue)
    if UIApplication.shared.applicationState == .active, host().showsShareFailure(device: deviceName, failure: failure) { return }
    Self.notify(item: item, deviceName: deviceName, failure: failure)
  }

  private static func notify(item: SystemInboxItem, deviceName: String, failure: ShareSendFailure) {
    let content = UNMutableNotificationContent()
    content.title = String(localized: "Couldn’t Send to \(deviceName)")
    content.body = item.title.isEmpty ? failure.detail : "\(item.title)\n\(failure.detail)"
    content.categoryIdentifier = notificationCategory
    content.threadIdentifier = notificationCategory
    let request = UNNotificationRequest(identifier: "ardia-share-\(item.id.uuidString)", content: content, trigger: nil)
    Task {
      let settings = await UNUserNotificationCenter.current().notificationSettings()
      guard settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional else { return }
      try? await UNUserNotificationCenter.current().add(request)
    }
  }

  private func facts(_ service: SyncService, isDemo: Bool) -> ShareDeliveryFacts {
    if isDemo {
      let spaces = service.snapshot.profiles.map(\.syncId)
      let macs = service.snapshot.devices.filter { !$0.isCurrent }.map(\.id)
      return ShareDeliveryFacts(syncEnabled: true, settled: true, spacesByMac: Dictionary(uniqueKeysWithValues: macs.map { ($0, spaces) }))
    }
    var spacesByMac: [String: [String]] = [:]
    let ordered = service.snapshot.profiles.sorted { $0.isDefault && !$1.isDefault }
    for profile in ordered {
      for device in service.devicesThatReceiveTabs(in: profile.syncId) { spacesByMac[device.id, default: []].append(profile.syncId) }
    }
    return ShareDeliveryFacts(syncEnabled: service.isEnabled, settled: settled(service), spacesByMac: spacesByMac)
  }

  private func demoDevice(_ item: SystemInboxItem, isDemo: Bool) -> SyncedDevice? {
    guard isDemo, let device = item.device else { return nil }
    return SyncedDevice(id: device.id, name: device.name, kind: device.kind, lastSeen: nil, isCurrent: false, canReceiveTabs: true)
  }

  private func settled(_ service: SyncService) -> Bool {
    !service.isEnabled || service.phase == .updated
  }

  private func waitForSync(_ sends: [SystemInboxItem]) async {
    let ids = Set(sends.compactMap(\.device?.id))
    let deadline = ContinuousClock.now + Self.syncWait
    while ContinuousClock.now < deadline, !Task.isCancelled {
      let host = host()
      let service = host.service
      if host.isDemo || settled(service) || ids.allSatisfy({ id in service.snapshot.devices.contains { $0.id == id } }) { return }
      try? await Task.sleep(for: .milliseconds(250))
    }
  }
}
