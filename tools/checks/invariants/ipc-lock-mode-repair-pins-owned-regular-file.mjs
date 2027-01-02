import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

function linuxLockRepairIssues(source) {
  const body = functionBody(source, "repair_owned_lock_mode");
  if (!body) return ["missing repair_owned_lock_mode"];
  const issues = [];
  if (!/\blibc::O_PATH\b/.test(body)) issues.push("missing O_PATH");
  if (!/\blibc::O_NOFOLLOW\b/.test(body)) issues.push("missing O_NOFOLLOW");
  if (!/\blibc::O_CLOEXEC\b/.test(body)) issues.push("missing O_CLOEXEC");
  if (!/\.is_file\(\)/.test(body)) issues.push("missing regular-file check");
  if (!/\.nlink\(\)\s*!=\s*1\b/.test(body)) issues.push("missing single-link check");
  if (!/\.uid\(\)\s*!=\s*unsafe\s*\{\s*libc::geteuid\(\)\s*\}/.test(body)) issues.push("missing owner check");
  if (!/set_permissions\s*\(\s*format!\(\s*"\/proc\/self\/fd\/\{\}"/.test(body)) issues.push("missing /proc/self/fd chmod");
  if (!/from_mode\(\s*0o600\s*\)/.test(body)) issues.push("missing 0o600 mode");
  if (/\blibc::(?:chmod|fchmodat)\s*\(/.test(body) || /set_permissions\s*\(\s*path\b/.test(body)) {
    issues.push("direct path chmod bypasses pinned fd");
  }
  return issues;
}

function macosLockRepairIssues(source) {
  const body = functionBody(source, "repair_owned_lock_mode");
  if (!body) return ["missing repair_owned_lock_mode"];
  const issues = [];
  if (!/\bsymlink_metadata\s*\(/.test(body)) issues.push("missing symlink_metadata");
  if (!/\.is_file\(\)/.test(body)) issues.push("missing regular-file check");
  if (!/\.nlink\(\)\s*!=\s*1\b/.test(body)) issues.push("missing single-link check");
  if (!/\.uid\(\)\s*!=\s*unsafe\s*\{\s*libc::geteuid\(\)\s*\}/.test(body)) issues.push("missing owner check");
  if (!/\blibc::fchmodat\s*\([\s\S]*\b0o600\b[\s\S]*\blibc::AT_SYMLINK_NOFOLLOW\b/.test(body)) {
    issues.push("missing fchmodat AT_SYMLINK_NOFOLLOW 0o600");
  }
  if (/\blibc::chmod\s*\(|\bset_permissions\s*\(/.test(body)) issues.push("direct path chmod follows symlinks");
  return issues;
}

const GOOD_LINUX = `
pub(crate) fn repair_owned_lock_mode(path: &Path) -> bool {
    let Ok(lock) = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return false;
    };
    let Ok(meta) = lock.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } {
        return false;
    }
    std::fs::set_permissions(
        format!("/proc/self/fd/{}", lock.as_raw_fd()),
        std::fs::Permissions::from_mode(0o600),
    )
    .is_ok()
}
`;

const GOOD_MACOS = `
pub(crate) fn repair_owned_lock_mode(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !meta.file_type().is_file() || meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } {
        return false;
    }
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe {
        libc::fchmodat(libc::AT_FDCWD, name.as_ptr(), 0o600, libc::AT_SYMLINK_NOFOLLOW) == 0
    }
}
`;

test("IPC lock mode repair guard catches stubs and unsafe chmod patterns", () => {
  assert.deepEqual(linuxLockRepairIssues(GOOD_LINUX), []);
  assert.deepEqual(macosLockRepairIssues(GOOD_MACOS), []);
  assert.ok(linuxLockRepairIssues("pub(crate) fn repair_owned_lock_mode(_path: &Path) -> bool { false }").length > 0);
  assert.deepEqual(
    linuxLockRepairIssues(GOOD_LINUX.replace(" | libc::O_NOFOLLOW", "")),
    ["missing O_NOFOLLOW"],
  );
  assert.deepEqual(
    linuxLockRepairIssues(GOOD_LINUX.replace(" | libc::O_CLOEXEC", "")),
    ["missing O_CLOEXEC"],
  );
  assert.deepEqual(
    linuxLockRepairIssues(GOOD_LINUX.replace("|| meta.nlink() != 1 ", "")),
    ["missing single-link check"],
  );
  assert.deepEqual(
    linuxLockRepairIssues(GOOD_LINUX.replace('format!("/proc/self/fd/{}", lock.as_raw_fd())', "path")),
    ["missing /proc/self/fd chmod", "direct path chmod bypasses pinned fd"],
  );
  assert.deepEqual(
    macosLockRepairIssues(GOOD_MACOS.replace("|| meta.nlink() != 1 ", "")),
    ["missing single-link check"],
  );
  assert.deepEqual(
    macosLockRepairIssues(GOOD_MACOS.replace("libc::AT_SYMLINK_NOFOLLOW", "0")),
    ["missing fchmodat AT_SYMLINK_NOFOLLOW 0o600"],
  );
});

test("Unix control socket lock repair pins owned single-link regular files (#13554)", () => {
  assert.deepEqual(linuxLockRepairIssues(production(read(`${app}/ipc/unix/platform.rs`))), []);
  assert.deepEqual(macosLockRepairIssues(production(read(`${app}/ipc/unix/macos.rs`))), []);
  const stubs = JSON.parse(read("spec/desktop-stubs/app.ipc.unix.json"));
  assert.equal("repair_owned_lock_mode" in stubs.stubs, false);
});
