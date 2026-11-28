import Darwin
import Foundation

extension PluginFileStore {
  static func writeAll(_ fd: Int32, _ data: Data) -> Bool {
    var written = 0
    while written < data.count {
      let step = data.withUnsafeBytes { Darwin.write(fd, $0.baseAddress! + written, data.count - written) }
      if step < 0 && errno == EINTR { continue }
      if step <= 0 { return false }
      written += step
    }
    return true
  }

  func result(_ directory: Directory, _ name: String) -> Result<[String: Any], PluginFileFailure> {
    var info = stat()
    guard fstatat(directory.fd, name, &info, AT_SYMLINK_NOFOLLOW) == 0 else { return .failure(PluginFileFailure(.unavailable, "the file vanished right after it was written")) }
    return .success(["size": Int64(info.st_size), "mtimeMs": Self.mtimeMs(info)])
  }

  func write(_ path: String, data: Data, exclusive: Bool) -> Result<[String: Any], PluginFileFailure> {
    guard data.count <= Self.maxData else { return .failure(PluginFileFailure(.tooLarge, "a write carries at most 4 MiB")) }
    let parts: [String]
    switch Self.segments(path, allowRoot: false) {
    case .failure(let failure): return .failure(failure)
    case .success(let found): parts = found
    }
    let opened: OpenedRoot
    switch openRoot() {
    case .failure(let failure): return .failure(failure)
    case .success(let root): opened = root
    }
    return coordinate(path, deleting: false, always: !isData && !exclusive) {
      let directory: Directory
      switch walk(opened, parts.dropLast(), create: true) {
      case .failure(let failure): return .failure(failure)
      case .success(let found): directory = found
      }
      let name = parts.last!
      var existing = stat()
      var replacing: stat?
      if fstatat(directory.fd, name, &existing, AT_SYMLINK_NOFOLLOW) == 0 {
        switch existing.st_mode & S_IFMT {
        case S_IFREG where existing.st_nlink > 1: return .failure(Self.hardLinkRefusal)
        case S_IFREG: replacing = existing
        case S_IFLNK: return .failure(PluginFileFailure(.refused, "the file is a link"))
        case S_IFDIR: return .failure(PluginFileFailure(.refused, "that's a folder, not a file"))
        default: return .failure(PluginFileFailure(.refused, "that isn't a plain file"))
        }
        if exclusive { return .failure(PluginFileFailure(.exists, "the file already exists")) }
      } else if exclusive, Self.hasPlaceholder(in: directory, name) != nil {
        return .failure(PluginFileFailure(.exists, "the file already exists"))
      }
      let oldSize = replacing.map { Int64($0.st_size) } ?? 0
      if isData, let quota, usage(opened) - oldSize + Int64(data.count) > quota.cap {
        return .failure(PluginFileFailure(.tooLarge, "the plugin's files would pass \(quota.cap >> 20) MiB"))
      }
      if let failure = committed(directory, in: opened, "temporary") { return .failure(failure) }
      let placed: Result<Void, PluginFileFailure> = gated {
        mutating("write")
        guard intact(directory, in: opened) else { return .failure(Self.movedOut) }
        let stage: PrivateStage
        switch makePrivateStage(in: directory) {
        case .failure(let failure): return .failure(failure)
        case .success(let made): stage = made
        }
        let fail = { (failure: PluginFileFailure) -> Result<Void, PluginFileFailure> in
          .failure(self.discard(stage, in: directory) ? failure : failure.leaving(stage.name))
        }
        let fd = openat(stage.fd, PrivateStage.entry, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return fail(PluginFileFailure(.unavailable, "the file couldn't be written (\(Self.errnoText(errno)))")) }
        let made = PluginFileIdentity(fd: fd)
        var copied: PluginFileMetadata?
        if replacing != nil {
          switch PluginFileMetadata.read(directory.fd, name) {
          case .failure(let failure):
            Darwin.close(fd)
            return fail(failure)
          case .success(let found):
            copied = found
          }
          guard let replacing, copied!.identity == PluginFileIdentity(replacing) else {
            Darwin.close(fd)
            return fail(PluginFileFailure(.refused, "the file changed while Ardia saved over it, so it was left alone"))
          }
        }
        let complete = Self.writeAll(fd, data) && fsync(fd) == 0
        guard complete, made != nil else {
          Darwin.close(fd)
          return fail(PluginFileFailure(.unavailable, "the file couldn't be written"))
        }
        if let copied {
          if let problem = copied.apply(to: fd) {
            Darwin.close(fd)
            return fail(problem)
          }
        } else if fchmod(fd, fileMode) != 0 {
          Darwin.close(fd)
          return fail(PluginFileFailure(.unavailable, "the new file's permissions couldn't be set"))
        }
        Darwin.close(fd)
        mutating("rename")
        if let copied {
          guard case .success(let now) = PluginFileMetadata.read(directory.fd, name), now == copied else {
            return fail(PluginFileFailure(.refused, "the file changed while Ardia saved over it, so it was left alone"))
          }
        } else if entryIdentity(directory, name) != nil, !exclusive {
          return fail(PluginFileFailure(.refused, "a file appeared at that name while Ardia saved, so it was left alone"))
        }
        guard intact(directory, in: opened) else { return fail(Self.movedOut) }
        guard stagedIdentity(stage) == made else { return fail(PluginFileFailure(.refused, "Ardia's copy was replaced before it was saved")) }
        mutating("publish")
        guard let copied else {
          guard renameatx_np(stage.fd, PrivateStage.entry, directory.fd, name, UInt32(RENAME_EXCL)) == 0 else {
            let code = errno
            if code == EEXIST { return fail(exclusive ? PluginFileFailure(.exists, "the file already exists") : PluginFileFailure(.refused, "a file appeared at that name while Ardia saved, so it was left alone")) }
            if code == EISDIR || code == ENOTDIR || code == ENOTEMPTY { return fail(PluginFileFailure(.refused, "that's a folder, not a file")) }
            return fail(PluginFileFailure(.unavailable, "the file couldn't be saved (\(Self.errnoText(code)))"))
          }
          mutating("placed")
          discard(stage, in: directory)
          return intact(directory, in: opened) ? .success(()) : .failure(Self.movedOut)
        }
        guard renameatx_np(stage.fd, PrivateStage.entry, directory.fd, name, UInt32(RENAME_SWAP)) == 0 else {
          let code = errno
          if code == ENOENT { return fail(PluginFileFailure(.refused, "the file went away while Ardia saved over it, so nothing was saved")) }
          if code == EISDIR || code == ENOTDIR || code == ENOTEMPTY { return fail(PluginFileFailure(.refused, "that's a folder, not a file")) }
          return fail(PluginFileFailure(.unavailable, "the file couldn't be saved (\(Self.errnoText(code)))"))
        }
        mutating("swapped")
        if case .success(let swappedOut) = PluginFileMetadata.read(stage.fd, PrivateStage.entry), swappedOut == copied {
          guard discard(stage, in: directory) else {
            return .failure(PluginFileFailure(.unavailable, "the file was saved, but its old copy couldn't be removed and is still in “\(stage.name)”"))
          }
          mutating("placed")
          return intact(directory, in: opened) ? .success(()) : .failure(Self.movedOut)
        }
        return .failure(undoSwap(stage, name, made, in: directory))
      }
      if case .failure(let failure) = placed { return .failure(failure) }
      let answer = result(directory, name)
      if isData, case .success(let values) = answer, let size = values["size"] as? Int64 { quota?.adjust(root, by: size - oldSize) }
      return answer
    }
  }

  func undoSwap(_ stage: PrivateStage, _ name: String, _ made: PluginFileIdentity?, in directory: Directory) -> PluginFileFailure {
    let taken = "another file took that name while Ardia saved"
    guard renameatx_np(stage.fd, PrivateStage.entry, directory.fd, name, UInt32(RENAME_SWAP)) == 0 else {
      guard let visible = bringOut(stage, beside: name, in: directory) else {
        let kept = stage.name
        Darwin.close(stage.fd)
        return PluginFileFailure(.refused, "\(taken); Ardia's copy is at the name and the other file is kept in “\(kept)”")
      }
      discard(stage, in: directory)
      return PluginFileFailure(.refused, "\(taken); Ardia's copy is at the name and the other file is kept as “\(visible)”")
    }
    mutating("swappedBack")
    if let made, stagedIdentity(stage) == made {
      discard(stage, in: directory)
      return PluginFileFailure(.refused, "\(taken), so it was left alone")
    }
    guard let visible = bringOut(stage, beside: name, in: directory) else {
      let kept = stage.name
      Darwin.close(stage.fd)
      return PluginFileFailure(.refused, "\(taken), and a newer one came while Ardia put it back; the first is at the name and the newer one is kept in “\(kept)”")
    }
    discard(stage, in: directory)
    return PluginFileFailure(.refused, "\(taken), and a newer one came while Ardia put it back; the first is at the name and the newer one is kept as “\(visible)”")
  }

  func append(_ path: String, data: Data) -> Result<[String: Any], PluginFileFailure> {
    guard data.count <= Self.maxData else { return .failure(PluginFileFailure(.tooLarge, "an append carries at most 4 MiB")) }
    let parts: [String]
    switch Self.segments(path, allowRoot: false) {
    case .failure(let failure): return .failure(failure)
    case .success(let found): parts = found
    }
    let opened: OpenedRoot
    switch openRoot() {
    case .failure(let failure): return .failure(failure)
    case .success(let root): opened = root
    }
    return coordinate(path, deleting: false) {
      let directory: Directory
      switch walk(opened, parts.dropLast(), create: true) {
      case .failure(let failure): return .failure(failure)
      case .success(let found): directory = found
      }
      let name = parts.last!
      if isData, let quota, usage(opened) + Int64(data.count) > quota.cap {
        return .failure(PluginFileFailure(.tooLarge, "the plugin's files would pass \(quota.cap >> 20) MiB"))
      }
      if Self.hasPlaceholder(in: directory, name) != nil {
        var info = stat()
        if fstatat(directory.fd, name, &info, AT_SYMLINK_NOFOLLOW) != 0 {
          requestDownload(path)
          return .failure(PluginFileFailure(.unavailable, "the file isn't downloaded yet"))
        }
      }
      var existing = stat()
      let existed = fstatat(directory.fd, name, &existing, AT_SYMLINK_NOFOLLOW) == 0
      if existed, (existing.st_mode & S_IFMT) == S_IFREG, isDataless(existing, path) {
        requestDownload(path)
        return .failure(PluginFileFailure(.unavailable, "the file isn't downloaded yet"))
      }
      if let failure = committed(directory, in: opened, "append") { return .failure(failure) }
      return gated {
        mutating("append")
        guard intact(directory, in: opened) else { return .failure(Self.movedOut) }
        let flags = O_WRONLY | O_APPEND | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC
        var createdHere = false
        var fd: Int32 = -1
        if !existed {
          fd = openat(directory.fd, name, flags | O_CREAT | O_EXCL, fileMode)
          createdHere = fd >= 0
        }
        if fd < 0, existed || errno == EEXIST { fd = openat(directory.fd, name, flags) }
        guard fd >= 0 else {
          let code = errno
          if code == ELOOP { return .failure(PluginFileFailure(.refused, "the file is a link")) }
          if code == EISDIR { return .failure(PluginFileFailure(.refused, "that's a folder, not a file")) }
          if code == ENXIO { return .failure(PluginFileFailure(.refused, "that isn't a plain file")) }
          return .failure(PluginFileFailure(.unavailable, "the file couldn't be opened (\(Self.errnoText(code)))"))
        }
        defer { Darwin.close(fd) }
        let made = createdHere ? PluginFileIdentity(fd: fd) : nil
        var info = stat()
        let refuse = { (failure: PluginFileFailure) -> Result<[String: Any], PluginFileFailure> in
          .failure(self.unlinkOwn(directory, name, made) ? failure : failure.leaving(name))
        }
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else { return refuse(PluginFileFailure(.refused, "that isn't a plain file")) }
        guard info.st_nlink <= 1 else { return refuse(Self.hardLinkRefusal) }
        guard intact(directory, in: opened), confinedFile(fd, in: opened) else { return refuse(PluginFileFailure(.refused, "the file moved out of the root")) }
        _ = fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) & ~O_NONBLOCK)
        let before = info.st_size
        let written = Self.writeAll(fd, data)
        let synced = written && fsync(fd) == 0
        let after = fstat(fd, &info) == 0 ? info.st_size : before
        if isData { quota?.adjust(root, by: Int64(after - before)) }
        mutating("appended")
        guard intact(directory, in: opened), confinedFile(fd, in: opened) else { return .failure(PluginFileFailure(.refused, "the file moved out of the root while Ardia appended; what was written stays in it")) }
        guard written else { return .failure(PluginFileFailure(.unavailable, "the file couldn't be written")) }
        guard synced else { return .failure(PluginFileFailure(.unavailable, "the file couldn't be saved")) }
        return .success(["size": Int64(after), "mtimeMs": Self.mtimeMs(info)])
      }
    }
  }
}

struct PluginFileMetadata: Equatable {
  let identity: PluginFileIdentity
  let mode: mode_t
  let owner: uid_t
  let group: gid_t
  let acl: String?

  static func read(_ directory: Int32, _ name: String) -> Result<PluginFileMetadata, PluginFileFailure> {
    let fd = openat(directory, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
    guard fd >= 0 else { return .failure(PluginFileFailure(.refused, "the file it replaces couldn't be opened to keep its permissions")) }
    defer { Darwin.close(fd) }
    return of(fd)
  }

  static func of(_ fd: Int32) -> Result<PluginFileMetadata, PluginFileFailure> {
    var info = stat()
    guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else { return .failure(PluginFileFailure(.refused, "that isn't a plain file")) }
    errno = 0
    var text: String?
    if let acl = acl_get_fd_np(fd, ACL_TYPE_EXTENDED) {
      defer { acl_free(UnsafeMutableRawPointer(acl)) }
      guard let rendered = acl_to_text(acl, nil) else { return .failure(PluginFileFailure(.refused, "the file's access list couldn't be read, so it wasn't replaced")) }
      text = String(cString: rendered)
      acl_free(UnsafeMutableRawPointer(rendered))
    } else if errno != ENOENT && errno != 0 {
      return .failure(PluginFileFailure(.refused, "the file's access list couldn't be read, so it wasn't replaced"))
    }
    return .success(PluginFileMetadata(identity: PluginFileIdentity(info), mode: info.st_mode & 0o7777, owner: info.st_uid, group: info.st_gid, acl: text))
  }

  func apply(to fd: Int32) -> PluginFileFailure? {
    let refused = PluginFileFailure(.refused, "the file's owner, permissions or access list couldn't be kept, so it wasn't replaced")
    var info = stat()
    guard fstat(fd, &info) == 0 else { return refused }
    if info.st_uid != owner || info.st_gid != group {
      guard fchown(fd, owner, group) == 0 else { return refused }
    }
    guard fchmod(fd, mode) == 0 else { return refused }
    guard let wanted = acl.map({ acl_from_text($0) }) ?? acl_init(0) else { return refused }
    defer { acl_free(UnsafeMutableRawPointer(wanted)) }
    guard acl_set_fd_np(fd, wanted, ACL_TYPE_EXTENDED) == 0 else { return refused }
    guard case .success(let now) = Self.of(fd), now.mode == mode, now.owner == owner, now.group == group, now.acl == acl else { return refused }
    return nil
  }

}
