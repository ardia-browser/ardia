#!/usr/bin/env python3
"""Makes siso's recorded state agree with a restored tree wherever the bytes are the same, so a tree that moved between
machines (a restored snapshot, a new runner image) builds incrementally instead of from scratch.

  mtime_rescue.py --out <out dir> [--siso <siso binary>] [--writable <prefix>]... [--dry-run]

It exports .siso_fs_state (siso fs export), and for every file or symlink entry whose mtime on disk differs from the
recorded one it checks the content: a file's SHA-256 against the recorded digest, a symlink's target against the
recorded target. When they match it puts the recorded mtime back on the disk if the path is under a --writable prefix
(default: the Chromium src the out dir belongs to), and otherwise (Xcode, a toolchain mount) patches the entry to the
disk's mtime and imports the state back (siso fs import). Entries whose content differs are left for siso to rebuild.
It prints how many entries were already right, restored, patched and changed.
"""

import argparse
import gzip
import hashlib
import json
import os
import pathlib
import stat
import subprocess
import sys
import threading

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[3] / "scripts/build/linux"))
import interruptible

FILE, SYMLINK = 1, 3
DRIFT_LIMIT = 64


def sha256(path):
    with open(path, "rb") as f:
        if hasattr(hashlib, "file_digest"):
            return hashlib.file_digest(f, "sha256").hexdigest()
        h = hashlib.sha256()
        for chunk in iter(lambda: f.read(1 << 22), b""):
            h.update(chunk)
        return h.hexdigest()


def judge(entry, writable):
    name = entry["name"]
    recorded = int(entry.get("id", {}).get("mod_time", 0))
    try:
        st = os.lstat(name)
    except FileNotFoundError:
        return "missing", entry
    if st.st_mtime_ns == recorded:
        return "right", entry
    kind = entry.get("kind")
    if kind == SYMLINK:
        if not os.path.islink(name) or os.readlink(name) != entry.get("target"):
            return "changed", entry
    elif kind == FILE:
        digest = entry.get("digest")
        if not digest or not os.path.isfile(name) or os.path.islink(name):
            return "changed", entry
        if st.st_size != int(digest.get("size_bytes", -1)) or sha256(name) != digest.get("hash"):
            return "changed", entry
    else:
        return "right", entry
    if any(name.startswith(prefix) for prefix in writable):
        return "restore", entry
    return "patch", entry


def scan_mtimes(entries, max_mismatches=0):
    if len(entries) <= 512:
        right = 0
        missing = 0
        mismatched = []
        for name, recorded in entries:
            try:
                if os.lstat(name).st_mtime_ns != recorded:
                    if len(mismatched) >= max_mismatches:
                        return 0, 0, None
                    mismatched.append((name, recorded))
                else:
                    right += 1
            except FileNotFoundError:
                missing += 1
        return right, missing, mismatched
    workers = min(16, (os.cpu_count() or 6) * 2)
    chunk_size = max(256, (len(entries) + workers * 4 - 1) // (workers * 4))
    chunks = [entries[i:i + chunk_size] for i in range(0, len(entries), chunk_size)]
    overflow = threading.Event()

    def check_chunk(chunk):
        right = 0
        missing = 0
        mismatched = []
        for name, recorded in chunk:
            if overflow.is_set():
                return 0, 0, None
            try:
                if os.lstat(name).st_mtime_ns != recorded:
                    if len(mismatched) >= max_mismatches:
                        overflow.set()
                        return 0, 0, None
                    mismatched.append((name, recorded))
                else:
                    right += 1
            except FileNotFoundError:
                missing += 1
        return right, missing, mismatched

    total_right = 0
    total_missing = 0
    all_mismatched = []
    with interruptible.Pool(workers) as pool:
        for right, missing, mismatched in pool.ordered(check_chunk, chunks):
            if mismatched is None or overflow.is_set():
                return 0, 0, None
            total_right += right
            total_missing += missing
            all_mismatched.extend(mismatched)
            if len(all_mismatched) > max_mismatches:
                overflow.set()
                return 0, 0, None
    return total_right, total_missing, all_mismatched


def mtimes_match(record, state):
    if record.get("out") != str(state.parent) or record.get("state") != sha256(state):
        return False
    _, _, mismatched = scan_mtimes(record["entries"], max_mismatches=0)
    return mismatched == []


def collect_drift(entries, writable, limit=DRIFT_LIMIT):
    candidates = [
        e for e in entries
        if e.get("kind") in (FILE, SYMLINK) and any(e["name"].startswith(prefix) for prefix in writable)
    ]
    if not candidates:
        return []

    def check_entry(entry, overflow=None):
        if overflow is not None and overflow.is_set():
            return None
        name = entry["name"]
        recorded = int(entry.get("id", {}).get("mod_time", 0))
        try:
            st = os.lstat(name)
        except FileNotFoundError:
            return None
        if st.st_mtime_ns == recorded:
            return None
        return entry

    if len(candidates) <= 512:
        drifted = []
        for entry in candidates:
            hit = check_entry(entry)
            if hit is not None:
                drifted.append(hit)
                if len(drifted) > limit:
                    return []
    else:
        workers = min(16, (os.cpu_count() or 6) * 2)
        chunk_size = max(256, (len(candidates) + workers * 4 - 1) // (workers * 4))
        chunks = [candidates[i:i + chunk_size] for i in range(0, len(candidates), chunk_size)]
        overflow = threading.Event()

        def check_chunk(chunk):
            found = []
            for entry in chunk:
                if overflow.is_set():
                    return None
                hit = check_entry(entry, overflow)
                if hit is not None:
                    found.append(hit)
                    if len(found) > limit:
                        overflow.set()
                        return None
            return found

        drifted = []
        with interruptible.Pool(workers) as pool:
            for found in pool.ordered(check_chunk, chunks):
                if found is None or overflow.is_set():
                    return []
                drifted.extend(found)
                if len(drifted) > limit:
                    overflow.set()
                    return []

    drift = []
    for e in drifted:
        name = e["name"]
        recorded = int(e.get("id", {}).get("mod_time", 0))
        kind = e.get("kind")
        if kind == FILE:
            digest = e.get("digest")
            if isinstance(digest, dict) and isinstance(digest.get("hash"), str) and digest.get("size_bytes") is not None:
                drift.append({
                    "name": name,
                    "mod_time": recorded,
                    "kind": FILE,
                    "hash": digest["hash"],
                    "size_bytes": int(digest["size_bytes"]),
                })
        elif kind == SYMLINK:
            if isinstance(e.get("target"), str):
                drift.append({
                    "name": name,
                    "mod_time": recorded,
                    "kind": SYMLINK,
                    "target": e["target"],
                })
    return drift


def rescue_from_record(record, state_path, writable, dry_run):
    if record.get("out") != str(state_path.parent) or record.get("state") != sha256(state_path):
        return None
    drift_by_name = {
        item["name"]: item
        for item in record.get("drift") or []
        if isinstance(item, dict) and isinstance(item.get("name"), str)
    }
    right, missing, mismatched = scan_mtimes(record["entries"], max_mismatches=len(drift_by_name))
    if mismatched is None:
        return None
    if not mismatched:
        return "mtime_rescue: all present entries match"
    verified = []
    for name, recorded in mismatched:
        spec = drift_by_name.get(name)
        if spec is None or spec.get("mod_time") != recorded:
            return None
        if not any(name.startswith(prefix) for prefix in writable):
            return None
        try:
            st = os.lstat(name)
        except FileNotFoundError:
            return None
        kind = spec.get("kind")
        if kind == SYMLINK:
            target = spec.get("target")
            if not stat.S_ISLNK(st.st_mode) or not isinstance(target, str) or os.readlink(name) != target:
                return None
        elif kind == FILE:
            size_bytes = spec.get("size_bytes")
            digest = spec.get("hash")
            if (not stat.S_ISREG(st.st_mode)
                    or not isinstance(size_bytes, int)
                    or isinstance(size_bytes, bool)
                    or not isinstance(digest, str)
                    or st.st_size != size_bytes
                    or sha256(name) != digest):
                return None
        else:
            return None
        verified.append((name, recorded, st.st_atime_ns))
    if not dry_run:
        for name, recorded, atime in verified:
            os.utime(name, ns=(atime, recorded), follow_symlinks=False)
    return f"mtime_rescue: {right} right, {len(verified)} restore, 0 patch, 0 changed, {missing} missing" + (" (dry run)" if dry_run else "")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", required=True)
    p.add_argument("--siso")
    p.add_argument("--save-mtimes", type=pathlib.Path)
    p.add_argument("--index", type=pathlib.Path)
    p.add_argument("--writable", action="append", default=[])
    p.add_argument("--dry-run", action="store_true")
    a = p.parse_args()
    out = pathlib.Path(a.out).resolve()
    src = out.parent.parent
    siso = a.siso or str(src / "third_party/siso/cipd/siso")
    given = a.writable or [str(pathlib.Path(a.out).parent.parent)]
    writable = sorted({str(pathlib.Path(w)) + "/" for w in given} | {str(pathlib.Path(w).resolve()) + "/" for w in given})
    state_path = out / ".siso_fs_state"
    if not state_path.exists():
        sys.exit(f"mtime_rescue: no .siso_fs_state in {out}")
    if a.index:
        expected = json.loads(a.index.read_text())["out"].get("mtimes_sha256")
        if expected:
            path = a.index.parent / "out/mtimes.gz"
            if sha256(path) != expected:
                sys.exit("mtime_rescue: recorded mtimes don't match their SHA-256")
            with gzip.open(path) as f:
                summary = rescue_from_record(json.load(f), state_path, writable, a.dry_run)
                if summary is not None:
                    print(summary)
                    return
    exported = subprocess.run([siso, "fs", "export", "-C", str(out)], capture_output=True, check=True).stdout
    state = json.loads(exported)
    if state.get("digest_function") not in (None, 1):
        sys.exit(f"mtime_rescue: unexpected digest function {state.get('digest_function')}")
    if a.save_mtimes:
        record = {"out": str(out), "state": sha256(state_path), "entries": [
            (e["name"], int(e.get("id", {}).get("mod_time", 0))) for e in state["entries"]
            if e.get("kind") in (FILE, SYMLINK)
        ]}
        drift = collect_drift(state["entries"], writable)
        if drift:
            record["drift"] = drift
        with gzip.open(a.save_mtimes, "wb", compresslevel=1) as f:
            f.write(json.dumps(record, separators=(",", ":")).encode())
        return
    counts = {"right": 0, "restore": 0, "patch": 0, "changed": 0, "missing": 0}
    patched = False
    with interruptible.Pool((os.cpu_count() or 8) * 2) as pool:
        for verdict, entry in pool.ordered(lambda e: judge(e, writable), state["entries"]):
            counts[verdict] += 1
            if a.dry_run or verdict not in ("restore", "patch"):
                continue
            recorded = int(entry["id"]["mod_time"])
            if verdict == "restore":
                st = os.lstat(entry["name"])
                os.utime(entry["name"], ns=(st.st_atime_ns, recorded), follow_symlinks=False)
            else:
                disk = os.lstat(entry["name"]).st_mtime_ns
                entry["id"]["mod_time"] = disk
                if "updated_time" in entry:
                    entry["updated_time"] = max(int(entry["updated_time"]), disk)
                patched = True
    if patched:
        subprocess.run([siso, "fs", "import", "-C", str(out)], input=json.dumps(state).encode(), check=True)
    print("mtime_rescue: " + ", ".join(f"{v} {k}" for k, v in counts.items()) + (" (dry run)" if a.dry_run else ""))


if __name__ == "__main__":
    interruptible.run(main)
