import Darwin
import Foundation

struct PrivateStage {
  static let entry = "file"
  let fd: Int32
  let name: String
  let identity: PluginFileIdentity
}

extension PluginFileStore {
  static func privateStageName() -> String { ".stage\(temporaryMarker)\(UUID().uuidString)" }

  func makePrivateStage(in directory: Directory) -> Result<PrivateStage, PluginFileFailure> {
    let name = Self.privateStageName()
    guard mkdirat(directory.fd, name, 0o700) == 0 else {
      return .failure(PluginFileFailure(.unavailable, "Ardia's private folder for saving couldn't be made (\(Self.errnoText(errno)))"))
    }
    let fd = openat(directory.fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
    let refused = PluginFileFailure(.refused, "Ardia's private folder for saving wasn't its own, so nothing was saved")
    guard fd >= 0 else { return .failure(refused) }
    var info = stat()
    guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFDIR, info.st_uid == geteuid(), info.st_nlink == 2, let identity = PluginFileIdentity(fd: fd),
      entryIdentity(directory, name) == identity, fchmod(fd, 0o700) == 0, let empty = acl_init(0)
    else {
      Darwin.close(fd)
      return .failure(refused)
    }
    defer { acl_free(UnsafeMutableRawPointer(empty)) }
    guard acl_set_fd_np(fd, empty, ACL_TYPE_EXTENDED) == 0 || errno == ENOENT else {
      Darwin.close(fd)
      _ = unlinkat(directory.fd, name, AT_REMOVEDIR)
      return .failure(refused)
    }
    return .success(PrivateStage(fd: fd, name: name, identity: identity))
  }

  func removeInside(_ stage: PrivateStage) -> Bool {
    if unlinkat(stage.fd, PrivateStage.entry, 0) == 0 || errno == ENOENT { return true }
    guard errno == EPERM || errno == EACCES else { return false }
    let fd = openat(stage.fd, PrivateStage.entry, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { return false }
    defer { Darwin.close(fd) }
    guard let empty = acl_init(0) else { return false }
    defer { acl_free(UnsafeMutableRawPointer(empty)) }
    guard acl_set_fd_np(fd, empty, ACL_TYPE_EXTENDED) == 0 else { return false }
    return unlinkat(stage.fd, PrivateStage.entry, 0) == 0 || errno == ENOENT
  }

  @discardableResult
  func discard(_ stage: PrivateStage, in directory: Directory) -> Bool {
    let emptied = removeInside(stage)
    Darwin.close(stage.fd)
    guard emptied, entryIdentity(directory, stage.name) == stage.identity else { return false }
    return unlinkat(directory.fd, stage.name, AT_REMOVEDIR) == 0 || errno == ENOENT
  }

  func stagedIdentity(_ stage: PrivateStage) -> PluginFileIdentity? {
    var info = stat()
    guard fstatat(stage.fd, PrivateStage.entry, &info, AT_SYMLINK_NOFOLLOW) == 0 else { return nil }
    return PluginFileIdentity(info)
  }

  func bringOut(_ stage: PrivateStage, beside name: String, in directory: Directory) -> String? {
    for _ in 0..<16 {
      let visible = Self.recoveryName(for: name)
      if renameatx_np(stage.fd, PrivateStage.entry, directory.fd, visible, UInt32(RENAME_EXCL)) == 0 { return visible }
      guard errno == EEXIST else { return nil }
    }
    return nil
  }

  func putBack(_ stage: PrivateStage, as name: String, in directory: Directory, _ failure: PluginFileFailure) -> PluginFileFailure {
    if renameatx_np(stage.fd, PrivateStage.entry, directory.fd, name, UInt32(RENAME_EXCL)) == 0 {
      discard(stage, in: directory)
      return failure
    }
    if let visible = bringOut(stage, beside: name, in: directory) {
      discard(stage, in: directory)
      return PluginFileFailure(failure.code, "\(failure.message); something else now has its name, so the file was kept as “\(visible)” beside it")
    }
    let kept = stage.name
    Darwin.close(stage.fd)
    return PluginFileFailure(failure.code, "\(failure.message); the file couldn't be put back and is kept in “\(kept)”")
  }

  @discardableResult
  func unlinkOwn(_ directory: Directory, _ name: String, _ made: PluginFileIdentity?) -> Bool {
    guard let made else { return true }
    guard let found = entryIdentity(directory, name) else { return true }
    guard found == made else { return true }
    mutating("unlink")
    guard case .success(let stage) = makePrivateStage(in: directory) else { return false }
    guard renameatx_np(directory.fd, name, stage.fd, PrivateStage.entry, UInt32(RENAME_EXCL)) == 0 else {
      let gone = errno == ENOENT
      discard(stage, in: directory)
      return gone
    }
    guard stagedIdentity(stage) == made else {
      let failure = putBack(stage, as: name, in: directory, PluginFileFailure(.refused, "another file took the name"))
      NSLog("[plugins] %@", failure.message)
      return true
    }
    return discard(stage, in: directory)
  }
}
