#!/usr/bin/env python3
"""A main-only seal on a sticky-disk tree: proves the tree a main job starts from is exactly the one the last
successful main job left, every byte of it.

  tripwire.py verify --root R --platform P --generation G --state S    before a main job builds
  tripwire.py seal --root R --platform P --generation G --state S --commit SHA --run ID
                                                                       after its build and package succeeded

The seal is a manifest of every entry under R (path, type, mode, size, mtime_ns, and the sha256 of each file or the
target of each symlink), gzip'd at R/.ardia-ci-seal/manifest.gz, plus an HMAC (TRIPWIRE_KEY, which only the
engine-publish environment holds) over the manifest's sha256, the platform, the generation, the commit and the run.
A mount point under R (the Windows toolchain's ciopfs view) fails both commands: tree.sh release unmounts it first, so
only the backing files are sealed.
verify hashes every file again and fails on any difference, a seal for another platform or generation, or a tree with
no seal; it leaves its table at S so seal re-hashes only what the build changed. An empty disk verifies as cold.
"""

import argparse
import gzip
import hashlib
import hmac
import json
import multiprocessing
import os
import pathlib
import shutil
import stat
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[3] / "scripts/platform/linux"))
import interruptible

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import tree_scan

SEAL_DIR = ".ardia-ci-seal"
SKIP = {SEAL_DIR, "lost+found"}
V2 = b"tripwire-v2\n"
LARGE_FILE_BYTES = 4 << 20
BATCH_MAX_FILES = 256
BATCH_MAX_BYTES = 8 << 20
DIRECT_SHARD_FILES = 64
FAN_OUT = frozenset({
    "chromium",
    "src",
    "third_party",
    "out",
    "obj",
    "gen",
    "blink",
    "renderer",
    "thinlto-cache",
    "depot_tools",
    "win_toolchain",
    "vs_files",
    "chrome",
    "components",
    "content",
    "v8",
})
verify_blob = None


def walk_entries(root):
    yield from tree_scan.walk(tree_scan.root_task(root, True), SKIP)


def escape(value):
    return value.replace("%", "%25").replace("\t", "%09").replace("\n", "%0a")


def unescape(value):
    return value.replace("%0a", "\n").replace("%09", "\t").replace("%25", "%")


def init_worker(reuse):
    global reuse_rows
    interruptible.let_go()
    os.environ.pop("TRIPWIRE_KEY", None)
    reuse_rows = reuse


def collect_shard(job):
    records = []
    for rel, full, st in tree_scan.entries(job):
        kind, mode, size, mtime = stat.S_IFMT(st.st_mode), st.st_mode & 0o7777, st.st_size, st.st_mtime_ns
        target = os.readlink(full) if stat.S_ISLNK(st.st_mode) else None
        records.append((rel, full, kind, mode, size, mtime, target))
    return records


def pack_lpt_batches(items):
    ordered = sorted(items, key=lambda item: item[2], reverse=True)
    batches = []
    current = []
    current_bytes = 0
    for item in ordered:
        size = item[2]
        if size >= LARGE_FILE_BYTES:
            batches.append([item])
            continue
        if current and (len(current) >= BATCH_MAX_FILES or current_bytes + size > BATCH_MAX_BYTES):
            batches.append(current)
            current = []
            current_bytes = 0
        current.append(item)
        current_bytes += size
    if current:
        batches.append(current)
    return batches


def hash_batch(batch):
    return [(idx, tree_scan.digest(full, size)) for idx, full, size in batch]


def metadata_diff(records, expected):
    seen = set()
    diff = []
    for rel, _full, kind, mode, size, mtime, target in records:
        seen.add(rel)
        old = expected.get(rel)
        if old is None:
            diff.append(rel)
            continue
        if kind == stat.S_IFREG:
            if old[:4] != (kind, mode, size, mtime):
                diff.append(rel)
        elif kind == stat.S_IFLNK:
            if old != (kind, mode, size, mtime, "->" + target):
                diff.append(rel)
        else:
            if old != (kind, mode, size, mtime, "special"):
                diff.append(rel)
    for rel in expected:
        if rel not in seen:
            diff.append(rel)
    diff.sort()
    return diff


def use_fork_pool():
    return sys.platform == "linux" and "fork" in multiprocessing.get_all_start_methods()


def make_pool(max_workers):
    if use_fork_pool():
        return interruptible.executor(
            max_workers,
            mp_context=multiprocessing.get_context("fork"),
            initializer=init_worker,
            initargs=({},),
        )
    return interruptible.executor(max_workers)


def verify_shards(task, skip, depth=0):
    name = os.path.basename(task[0])
    fan_out = name in FAN_OUT or name.startswith("Release_GN_")
    if depth >= 2 and not fan_out:
        yield task, None
        return
    files, children = tree_scan.directory(task, skip, ())
    yield task, [e.name for e in files]
    for child in children:
        yield from verify_shards(child, skip, depth + 1)


def find_prefix_end(blob, pos, prefix_bytes):
    n = len(blob)
    if pos >= n or not blob.startswith(prefix_bytes, pos):
        return pos
    step = 4096
    lo = pos
    while True:
        probe = lo + step
        if probe >= n:
            hi = n
            break
        nl = blob.find(b"\n", probe)
        if nl == -1 or nl + 1 >= n:
            hi = n
            break
        next_line = nl + 1
        if blob.startswith(prefix_bytes, next_line):
            lo = next_line
            step *= 2
        else:
            hi = next_line
            break
    while True:
        nl = blob.find(b"\n", lo)
        if nl == -1:
            return n
        after_lo = nl + 1
        if after_lo >= hi:
            return after_lo
        mid = (after_lo + hi) // 2
        mnl = blob.find(b"\n", mid)
        if mnl == -1 or mnl + 1 >= hi:
            cur = after_lo
            while cur < hi and blob.startswith(prefix_bytes, cur):
                c = blob.find(b"\n", cur)
                if c == -1:
                    return n
                cur = c + 1
            return cur
        cand = mnl + 1
        if blob.startswith(prefix_bytes, cand):
            lo = cand
        else:
            hi = cand


def line_size(blob, pos, nl):
    t1 = blob.find(b"\t", pos, nl)
    if t1 == -1:
        return 0
    t2 = blob.find(b"\t", t1 + 1, nl)
    if t2 == -1:
        return 0
    t3 = blob.find(b"\t", t2 + 1, nl)
    if t3 == -1:
        return 0
    t4 = blob.find(b"\t", t3 + 1, nl)
    if t4 == -1:
        return 0
    raw = blob[t3 + 1 : t4]
    return int(raw) if raw.isdigit() else 0


def partition_v2_jobs(root, blob):
    if not blob.startswith(V2) or not blob.endswith(b"\n"):
        return None
    raw_jobs = list(verify_shards(tree_scan.root_task(root, True), SKIP))
    pos = len(V2)
    n = len(blob)
    tasks = []
    for task, names in raw_jobs:
        if names is None:
            prefix_bytes = escape(task[1]).encode("utf-8", "surrogateescape")
            end = find_prefix_end(blob, pos, prefix_bytes)
            tasks.append((end - pos, (task, None), pos, end))
            pos = end
        else:
            if not names:
                continue
            chunk_names = []
            chunk_start = pos
            for name in names:
                nl = blob.find(b"\n", pos)
                if nl == -1:
                    return None
                line_end = nl + 1
                size = line_size(blob, pos, nl)
                if size >= LARGE_FILE_BYTES:
                    if chunk_names:
                        tasks.append((pos - chunk_start, (task, chunk_names), chunk_start, pos))
                        chunk_names = []
                    tasks.append((size + (1 << 40), (task, [name]), pos, line_end))
                    chunk_start = line_end
                else:
                    chunk_names.append(name)
                    if len(chunk_names) >= DIRECT_SHARD_FILES:
                        tasks.append((line_end - chunk_start, (task, chunk_names), chunk_start, line_end))
                        chunk_names = []
                        chunk_start = line_end
                pos = line_end
            if chunk_names:
                tasks.append((pos - chunk_start, (task, chunk_names), chunk_start, pos))
    if pos != n:
        return None
    tasks.sort(key=lambda item: item[0], reverse=True)
    return [(job, start, end) for _, job, start, end in tasks]


def verify_v2_shard(args):
    job, start, end = args
    blob = verify_blob
    pos = start
    to_hash = []
    count = 0
    try:
        for rel, full, st in tree_scan.entries(job):
            count += 1
            st_mode = st.st_mode
            kind = stat.S_IFMT(st_mode)
            mode = st_mode & 0o7777
            size = st.st_size
            mtime = st.st_mtime_ns
            prefix = f"{escape(rel)}\t{kind}\t{mode}\t{size}\t{mtime}\t".encode("utf-8", "surrogateescape")
            plen = len(prefix)
            if kind == stat.S_IFREG:
                line_end = pos + plen + 65
                if line_end > end or blob[pos : pos + plen] != prefix or blob.find(b"\n", pos + plen, line_end) != line_end - 1:
                    return "meta", None
                to_hash.append((rel, full, size, pos + plen))
                pos = line_end
            elif kind == stat.S_IFLNK:
                tail = ("->" + escape(os.readlink(full)) + "\n").encode("utf-8", "surrogateescape")
                line_end = pos + plen + len(tail)
                if line_end > end or blob[pos : pos + plen] != prefix or blob[pos + plen : line_end] != tail:
                    return "meta", None
                pos = line_end
            else:
                line_end = pos + plen + 8
                if line_end > end or blob[pos : pos + plen] != prefix or blob[pos + plen : line_end] != b"special\n":
                    return "meta", None
                pos = line_end
    except SystemExit as exc:
        return "exit", exc.code
    if pos != end:
        return "meta", None
    bad = []
    for rel, full, size, dig_pos in to_hash:
        actual = tree_scan.digest(full, size).encode("ascii")
        if blob[dig_pos : dig_pos + 64] != actual:
            bad.append(rel)
    if bad:
        return "hash", bad
    return "ok", count


def verify_v2(root, blob):
    global verify_blob
    tasks = partition_v2_jobs(root, blob)
    if tasks is None:
        return "meta", None
    if not tasks:
        return "ok", 0
    max_workers = min(os.cpu_count() or 1, len(tasks))
    verify_blob = blob
    total = 0
    bad = []
    try:
        if max_workers <= 1:
            for task in tasks:
                status, payload = verify_v2_shard(task)
                if status == "exit":
                    sys.exit(payload)
                if status == "meta":
                    return "meta", None
                if status == "hash":
                    bad.extend(payload)
                else:
                    total += payload
        else:
            with interruptible.Pool(make_pool(max_workers)) as pool:
                futures = [pool.submit(verify_v2_shard, task) for task in tasks]
                for fut in interruptible.completed(futures):
                    status, payload = fut.result()
                    if status == "exit":
                        for pending in futures:
                            pending.cancel()
                        sys.exit(payload)
                    if status == "meta":
                        for pending in futures:
                            pending.cancel()
                        return "meta", None
                    if status == "hash":
                        bad.extend(payload)
                    else:
                        total += payload
    finally:
        verify_blob = None
    if bad:
        return "hash", sorted(bad)
    return "ok", total


def collect_records(root, expected_blob=None):
    jobs = list(tree_scan.shards(tree_scan.root_task(root, True), SKIP, ()))
    walk_workers = tree_scan.workers(jobs)
    records = []
    if walk_workers <= 1:
        for job in jobs:
            records.extend(collect_shard(job))
        sealed = decode(expected_blob) if expected_blob is not None else None
    else:
        with interruptible.Pool(make_pool(walk_workers)) as pool:
            chunks = pool.ordered(collect_shard, jobs)
            sealed = decode(expected_blob) if expected_blob is not None else None
            for chunk in chunks:
                records.extend(chunk)
    return records, sealed


def hash_records(records, reuse=None):
    reuse = reuse or {}
    digests = [None] * len(records)
    to_hash = []
    for idx, (rel, full, kind, mode, size, mtime, _target) in enumerate(records):
        if kind != stat.S_IFREG:
            continue
        old = reuse.get(rel)
        if old and old[:4] == (kind, mode, size, mtime):
            digests[idx] = old[4]
        else:
            to_hash.append((idx, full, size))
    if to_hash:
        batches = pack_lpt_batches(to_hash)
        max_workers = min(os.cpu_count() or 1, len(batches))
        if max_workers <= 1:
            for batch in batches:
                for idx, value in hash_batch(batch):
                    digests[idx] = value
        else:
            with interruptible.Pool(make_pool(max_workers)) as pool:
                for result in pool.ordered(hash_batch, batches):
                    for idx, value in result:
                        digests[idx] = value
    rows = []
    for idx, (rel, _full, kind, mode, size, mtime, target) in enumerate(records):
        if kind == stat.S_IFLNK:
            value = "->" + escape(target)
        elif kind == stat.S_IFREG:
            value = digests[idx]
        else:
            value = "special"
        rows.append(f"{escape(rel)}\t{kind}\t{mode}\t{size}\t{mtime}\t{value}\n")
    return V2 + "".join(rows).encode("utf-8", "surrogateescape")


def scan(root, reuse=None, legacy=None):
    records, sealed = collect_records(root, expected_blob=legacy)
    return hash_records(records, reuse=reuse), sealed


def decode(blob):
    rows = {}
    if blob.startswith(V2):
        for line in blob.decode("utf-8", "surrogateescape").split("\n")[1:-1]:
            rel, kind, mode, size, mtime, value = line.split("\t")
            rows[unescape(rel)] = (int(kind), int(mode), int(size), int(mtime), unescape(value))
    else:
        for line in blob.decode("utf-8", "surrogateescape").split("\n"):
            if line:
                rel, *row = json.loads(line)
                rows[rel] = tuple(row)
    return rows


def signature(key, manifest_sha, platform, generation, commit, run, version=1):
    message = json.dumps([version, manifest_sha, platform, generation, commit, run])
    return hmac.new(key, message.encode(), hashlib.sha256).hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("command", choices=["verify", "seal"])
    p.add_argument("--root", required=True)
    p.add_argument("--platform", required=True)
    p.add_argument("--generation", required=True)
    p.add_argument("--state", required=True)
    p.add_argument("--commit", default="")
    p.add_argument("--run", default="")
    a = p.parse_args()
    key = os.environ.pop("TRIPWIRE_KEY", "").encode()
    if len(key) < 32:
        sys.exit("tripwire: TRIPWIRE_KEY is missing or short")
    root, seal_dir, state = pathlib.Path(a.root), pathlib.Path(a.root) / SEAL_DIR, pathlib.Path(a.state)

    if a.command == "verify":
        if not (seal_dir / "seal.json").exists():
            if any(e.name not in SKIP for e in root.iterdir()):
                sys.exit("tripwire: the tree has files but no seal: reseed it")
            state.write_text(json.dumps({"cold": True}))
            print("tripwire: empty disk (cold)")
            return
        seal = json.loads((seal_dir / "seal.json").read_text())
        blob = gzip.decompress((seal_dir / "manifest.gz").read_bytes())
        manifest_sha = hashlib.sha256(blob).hexdigest()
        version = seal.get("format", 1)
        if version not in (1, 2) or (version == 2) != blob.startswith(V2):
            sys.exit("tripwire: invalid seal format")
        expected = signature(key, manifest_sha, a.platform, a.generation, seal.get("commit", ""), seal.get("run", ""), version)
        if not hmac.compare_digest(expected, str(seal.get("mac", ""))):
            sys.exit("tripwire: the seal isn't a main job's for this platform and generation: reseed the tree")
        if version == 2:
            status, payload = verify_v2(root, blob)
            if status == "ok":
                shutil.copyfile(seal_dir / "manifest.gz", state)
                print(f"tripwire: {payload} entries match main's run {seal.get('run')} ({seal.get('commit', '')[:12]})")
                return
            if status == "hash":
                sys.exit(f"tripwire: {len(payload)} entries differ from main's run {seal.get('run')} (first: {payload[:5]}): "
                         "something other than a successful main job committed this disk. Reseed it and check "
                         "sticky-disk branch protection")
            records, _ = collect_records(root)
            sealed = decode(blob)
            diff = metadata_diff(records, sealed)
            if not diff:
                live = hash_records(records)
                now = decode(live)
                diff = sorted(set(now) ^ set(sealed) | {r for r in now.keys() & sealed.keys() if now[r] != sealed[r]})
            sys.exit(f"tripwire: {len(diff)} entries differ from main's run {seal.get('run')} (first: {diff[:5]}): "
                     "something other than a successful main job committed this disk. Reseed it and check "
                     "sticky-disk branch protection")
        records, sealed = collect_records(root, expected_blob=blob)
        diff = metadata_diff(records, sealed)
        if diff:
            sys.exit(f"tripwire: {len(diff)} entries differ from main's run {seal.get('run')} (first: {diff[:5]}): "
                     "something other than a successful main job committed this disk. Reseed it and check "
                     "sticky-disk branch protection")
        live = hash_records(records)
        now = decode(live)
        if now != sealed:
            diff = sorted(set(now) ^ set(sealed) | {r for r in now.keys() & sealed.keys() if now[r] != sealed[r]})
            sys.exit(f"tripwire: {len(diff)} entries differ from main's run {seal.get('run')} (first: {diff[:5]}): "
                     "something other than a successful main job committed this disk. Reseed it and check "
                     "sticky-disk branch protection")
        shutil.copyfile(seal_dir / "manifest.gz", state)
        count = live.count(b"\n") - 1
        print(f"tripwire: {count} entries match main's run {seal.get('run')} ({seal.get('commit', '')[:12]})")
        return

    reuse = None
    if state.exists():
        with state.open("rb") as f:
            if f.read(2) == b"\x1f\x8b":
                reuse = decode(gzip.decompress(state.read_bytes()))
    blob, _ = scan(root, reuse)
    manifest_sha = hashlib.sha256(blob).hexdigest()
    seal_dir.mkdir(exist_ok=True)
    (seal_dir / "manifest.gz.tmp").write_bytes(gzip.compress(blob, 1))
    body = {"format": 2, "platform": a.platform, "generation": a.generation, "commit": a.commit, "run": a.run,
            "mac": signature(key, manifest_sha, a.platform, a.generation, a.commit, a.run, 2)}
    (seal_dir / "seal.json.tmp").write_text(json.dumps(body, sort_keys=True) + "\n")
    os.replace(seal_dir / "manifest.gz.tmp", seal_dir / "manifest.gz")
    os.replace(seal_dir / "seal.json.tmp", seal_dir / "seal.json")
    count = blob.count(b"\n") - 1
    print(f"tripwire: sealed {count} entries for {a.platform} {a.generation} at {a.commit[:12]}")


if __name__ == "__main__":
    interruptible.run(main)
