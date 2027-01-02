import gzip
import hashlib
import json
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

CI = pathlib.Path(__file__).resolve().parents[1]
if str(CI) not in sys.path:
    sys.path.insert(0, str(CI))
import tree_scan
import tripwire

KEY = "k" * 40


def write_file(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, bytes):
        path.write_bytes(data)
    else:
        path.write_text(data)
    return path


def sign_v2(root, blob, platform="linux-x64", generation="g1", commit="a" * 40, run="1-1"):
    seal_dir = root / tripwire.SEAL_DIR
    seal_dir.mkdir(exist_ok=True)
    (seal_dir / "manifest.gz").write_bytes(gzip.compress(blob, 1))
    manifest_sha = hashlib.sha256(blob).hexdigest()
    body = {
        "format": 2,
        "platform": platform,
        "generation": generation,
        "commit": commit,
        "run": run,
        "mac": tripwire.signature(KEY.encode(), manifest_sha, platform, generation, commit, run, 2),
    }
    (seal_dir / "seal.json").write_text(json.dumps(body, sort_keys=True) + "\n")


class TripwireVerifyV2Test(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="tripwire-v2-test-"))
        self.root = self.tmp / "root"
        self.root.mkdir()
        self.state = self.tmp / "state"

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def run_cli(self, command, *extra):
        return subprocess.run(
            [
                sys.executable,
                "-I",
                str(CI / "tripwire.py"),
                command,
                "--root",
                str(self.root),
                "--platform",
                "linux-x64",
                "--generation",
                "g1",
                "--state",
                str(self.state),
                *extra,
            ],
            env={**os.environ, "TRIPWIRE_KEY": KEY},
            capture_output=True,
            text=True,
        )

    def seal(self):
        res = self.run_cli("seal", "--commit", "c" * 40, "--run", "9-1")
        self.assertEqual(res.returncode, 0, res.stderr)
        return res

    def test_find_prefix_end_handles_boundaries_and_large_sections(self):
        lines = (
            [b"a/f0\t1\n"]
            + [f"foo/item_{i:04d}\t{i}\n".encode() for i in range(400)]
            + [b"foo-bar/other\t1\n", b"z/last\t2\n"]
        )
        blob = tripwire.V2 + b"".join(lines)
        start_a = len(tripwire.V2)
        end_a = tripwire.find_prefix_end(blob, start_a, b"a/")
        self.assertEqual(blob[start_a:end_a], b"a/f0\t1\n")

        self.assertEqual(tripwire.find_prefix_end(blob, end_a, b"empty/"), end_a)

        end_foo = tripwire.find_prefix_end(blob, end_a, b"foo/")
        expected_foo = b"".join(lines[1:401])
        self.assertEqual(blob[end_a:end_foo], expected_foo)

        end_foobar = tripwire.find_prefix_end(blob, end_foo, b"foo-bar/")
        self.assertEqual(blob[end_foo:end_foobar], b"foo-bar/other\t1\n")

        end_z = tripwire.find_prefix_end(blob, end_foobar, b"z/")
        self.assertEqual(end_z, len(blob))

        huge_line = b"huge/" + b"x" * 10000 + b"\t1\n"
        huge_blob = tripwire.V2 + huge_line + b"next/a\t1\n"
        p0 = len(tripwire.V2)
        self.assertEqual(tripwire.find_prefix_end(huge_blob, p0, b"huge/"), p0 + len(huge_line))

    def test_partition_v2_jobs_splits_large_and_direct_shards_and_covers_blob(self):
        out = self.root / "chromium/src/out/Release_GN_linux_x64"
        write_file(out / "chrome", b"X" * (tripwire.LARGE_FILE_BYTES + 128))
        write_file(out / "lib.so", b"Y" * (tripwire.LARGE_FILE_BYTES + 512))
        for i in range(tripwire.DIRECT_SHARD_FILES + 25):
            write_file(out / "thinlto-cache" / f"lto_{i:03d}.o", f"lto-{i}")
        for i in range(4):
            write_file(self.root / "chromium/src/third_party/depot_tools/win_toolchain/vs_files" / f"sdk_{i}/h.h", f"h-{i}")
        (self.root / "chromium/src/components/empty_dir").mkdir(parents=True)

        blob, _ = tripwire.scan(self.root)
        tasks = tripwire.partition_v2_jobs(self.root, blob)
        self.assertIsNotNone(tasks)

        first_two = [job[1] for job, _, _ in tasks[:2]]
        self.assertEqual(first_two, [["lib.so"], ["chrome"]])

        direct_chunks = [job[1] for job, _, _ in tasks if job[1] is not None and job[0][1].endswith("thinlto-cache/")]
        self.assertEqual(len(direct_chunks), 2)
        self.assertEqual(len(direct_chunks[0]) + len(direct_chunks[1]), tripwire.DIRECT_SHARD_FILES + 25)

        spans = sorted((start, end) for _, start, end in tasks)
        cursor = len(tripwire.V2)
        for start, end in spans:
            self.assertEqual(start, cursor)
            cursor = end
        self.assertEqual(cursor, len(blob))

        self.assertIsNone(tripwire.partition_v2_jobs(self.root, blob[:-1]))
        self.assertIsNone(tripwire.partition_v2_jobs(self.root, blob + b"extra\t32768\t420\t1\t1\t" + b"0" * 64 + b"\n"))

    def test_verify_v2_uses_single_pool_and_skips_decode_collect_and_hash_records(self):
        out = self.root / "chromium/src/out/Release_GN_linux_x64"
        write_file(out / "chrome", b"C" * (tripwire.LARGE_FILE_BYTES + 64))
        for i in range(80):
            write_file(out / "thinlto-cache" / f"f{i:03d}.o", f"val-{i}")
        for i in range(4):
            write_file(self.root / "chromium/src/components" / f"c{i}" / "a.cc", f"cc-{i}")
        os.symlink("a.cc", self.root / "chromium/src/components/c0/link")
        if hasattr(os, "mkfifo"):
            os.mkfifo(self.root / "chromium/src/components/c0/pipe")
        self.seal()

        pool_calls = 0
        real_make_pool = tripwire.make_pool

        def counting_pool(workers):
            nonlocal pool_calls
            pool_calls += 1
            return real_make_pool(workers)

        argv = [
            "tripwire.py",
            "verify",
            "--root",
            str(self.root),
            "--platform",
            "linux-x64",
            "--generation",
            "g1",
            "--state",
            str(self.state),
        ]
        with mock.patch.dict(os.environ, {"TRIPWIRE_KEY": KEY}), \
                mock.patch.object(sys, "argv", argv), \
                mock.patch.object(tripwire, "make_pool", side_effect=counting_pool), \
                mock.patch.object(tripwire, "decode", side_effect=AssertionError("happy v2 must skip decode")), \
                mock.patch.object(tripwire, "collect_records", side_effect=AssertionError("happy v2 must skip collect_records")), \
                mock.patch.object(tripwire, "hash_records", side_effect=AssertionError("happy v2 must skip hash_records")):
            tripwire.main()

        self.assertLessEqual(pool_calls, 1)
        self.assertEqual(self.state.read_bytes(), (self.root / tripwire.SEAL_DIR / "manifest.gz").read_bytes())

    def test_verify_v2_catches_same_size_mtime_tamper_across_all_shard_types(self):
        big = write_file(self.root / "chromium/src/out/Release_GN_linux_x64/big.bin", b"A" * (tripwire.LARGE_FILE_BYTES + 16))
        direct = write_file(self.root / "chromium/src/out/Release_GN_linux_x64/small.txt", "hello")
        sub = write_file(self.root / "chromium/src/components/alpha/sub.cc", "world")
        self.seal()

        for target, replacement in (
            (big, b"B" + b"A" * (tripwire.LARGE_FILE_BYTES + 15)),
            (direct, b"hellO"),
            (sub, b"worlD"),
        ):
            st = target.stat()
            target.write_bytes(replacement)
            os.utime(target, ns=(st.st_atime_ns, st.st_mtime_ns))

        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("3 entries differ", res.stderr)
        self.assertIn("chromium/src/components/alpha/sub.cc", res.stderr)
        self.assertIn("chromium/src/out/Release_GN_linux_x64/big.bin", res.stderr)
        self.assertIn("chromium/src/out/Release_GN_linux_x64/small.txt", res.stderr)

    def test_verify_v2_catches_all_metadata_and_manifest_corruptions(self):
        f1 = write_file(self.root / "chromium/src/components/a/one.cc", "one")
        f2 = write_file(self.root / "chromium/src/components/b/two.cc", "two")
        empty_dir = self.root / "chromium/src/components/c/empty"
        empty_dir.mkdir(parents=True)
        self.seal()

        blob = gzip.decompress((self.root / tripwire.SEAL_DIR / "manifest.gz").read_bytes())

        write_file(empty_dir / "sneaky.txt", "x")
        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("sneaky.txt", res.stderr)
        (empty_dir / "sneaky.txt").unlink()

        f2.unlink()
        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("two.cc", res.stderr)
        write_file(f2, "two")
        self.seal()
        blob = gzip.decompress((self.root / tripwire.SEAL_DIR / "manifest.gz").read_bytes())

        lines = blob.splitlines(keepends=True)
        swapped = lines[0] + lines[2] + lines[1]
        sign_v2(self.root, swapped)
        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)

        short_digest = lines[0] + lines[1].rsplit(b"\t", 1)[0] + b"\tabcd\n" + lines[2]
        sign_v2(self.root, short_digest)
        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("one.cc", res.stderr)

        sign_v2(self.root, blob)
        self.assertEqual(self.run_cli("verify").returncode, 0)

        f1_mode = f1.stat().st_mode
        f1.unlink()
        os.symlink("two.cc", f1)
        res = self.run_cli("verify")
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("one.cc", res.stderr)
        f1.unlink()
        write_file(f1, "one")
        os.chmod(f1, stat.S_IMODE(f1_mode))

    def test_verify_v2_fails_fast_without_hashing_on_root_and_subtree_metadata_diff(self):
        write_file(self.root / "chromium/src/components/a/one.cc", "one")
        self.seal()

        write_file(self.root / "extra.txt", "surprise")
        argv = [
            "tripwire.py",
            "verify",
            "--root",
            str(self.root),
            "--platform",
            "linux-x64",
            "--generation",
            "g1",
            "--state",
            str(self.state),
        ]
        with mock.patch.dict(os.environ, {"TRIPWIRE_KEY": KEY}), \
                mock.patch.object(sys, "argv", argv), \
                mock.patch.object(tree_scan, "digest", side_effect=AssertionError("must not hash on metadata diff")), \
                mock.patch.object(tripwire, "hash_records", side_effect=AssertionError("must not call hash_records")):
            with self.assertRaises(SystemExit) as ctx:
                tripwire.main()
        self.assertIn("extra.txt", str(ctx.exception))

        (self.root / "extra.txt").unlink()
        write_file(self.root / "chromium/src/components/a/two.cc", "two")
        with mock.patch.dict(os.environ, {"TRIPWIRE_KEY": KEY}), \
                mock.patch.object(sys, "argv", argv), \
                mock.patch.object(tree_scan, "digest", side_effect=AssertionError("must not hash shard on subtree meta diff")), \
                mock.patch.object(tripwire, "hash_records", side_effect=AssertionError("must not call hash_records")):
            with self.assertRaises(SystemExit) as ctx:
                tripwire.main()
        self.assertIn("two.cc", str(ctx.exception))

    def test_verify_v2_refuses_mount_point_in_subtree(self):
        write_file(self.root / "chromium/src/components/a/one.cc", "one")
        (self.root / "chromium/src/components/a/mounted").mkdir(parents=True)
        self.seal()
        blob = gzip.decompress((self.root / tripwire.SEAL_DIR / "manifest.gz").read_bytes())

        real_scandir = os.scandir

        class FakeEntry:
            def __init__(self, entry, fake_dev=None):
                self._entry = entry
                self.name = entry.name
                self.path = entry.path
                self._fake_dev = fake_dev

            def is_dir(self, follow_symlinks=True):
                return self._entry.is_dir(follow_symlinks=follow_symlinks)

            def stat(self, follow_symlinks=True):
                st = self._entry.stat(follow_symlinks=follow_symlinks)
                if self._fake_dev is None:
                    return st
                return mock.Mock(
                    st_dev=self._fake_dev,
                    st_ino=st.st_ino,
                    st_mode=st.st_mode,
                    st_size=st.st_size,
                    st_mtime_ns=st.st_mtime_ns,
                )

        class FakeScandir:
            def __init__(self, path):
                self._ctx = real_scandir(path)

            def __enter__(self):
                out = []
                for e in self._ctx.__enter__():
                    if e.name == "mounted":
                        st = e.stat(follow_symlinks=False)
                        out.append(FakeEntry(e, fake_dev=st.st_dev + 999))
                    else:
                        out.append(FakeEntry(e))
                return out

            def __exit__(self, *exc):
                return self._ctx.__exit__(*exc)

        with mock.patch.object(os, "scandir", side_effect=FakeScandir), \
                mock.patch.object(os, "cpu_count", return_value=1):
            with self.assertRaises(SystemExit) as ctx:
                tripwire.verify_v2(self.root, blob)
        self.assertIn("mount point", str(ctx.exception))

    def test_verify_v2_propagates_mount_point_exit_across_worker_pool(self):
        for name in ("a", "b", "c", "d"):
            write_file(self.root / "chromium/src/components" / name / "file.cc", name)
        (self.root / "chromium/src/components/b/mounted").mkdir(parents=True)
        self.seal()

        script = "\n".join([
            "import gzip, os, pathlib, sys",
            "from unittest import mock",
            f"sys.path.insert(0, {str(CI)!r})",
            "import tripwire",
            "if sys.platform == 'linux':",
            "    assert tripwire.use_fork_pool()",
            f"root = pathlib.Path({str(self.root)!r})",
            "blob = gzip.decompress((root / tripwire.SEAL_DIR / 'manifest.gz').read_bytes())",
            "real_scandir = os.scandir",
            "class FakeEntry:",
            "    def __init__(self, entry, fake_dev=None):",
            "        self._entry = entry",
            "        self.name = entry.name",
            "        self.path = entry.path",
            "        self._fake_dev = fake_dev",
            "    def is_dir(self, follow_symlinks=True):",
            "        return self._entry.is_dir(follow_symlinks=follow_symlinks)",
            "    def stat(self, follow_symlinks=True):",
            "        st = self._entry.stat(follow_symlinks=follow_symlinks)",
            "        if self._fake_dev is None:",
            "            return st",
            "        return mock.Mock(st_dev=self._fake_dev, st_ino=st.st_ino, st_mode=st.st_mode, st_size=st.st_size, st_mtime_ns=st.st_mtime_ns)",
            "class FakeScandir:",
            "    def __init__(self, path):",
            "        self._ctx = real_scandir(path)",
            "    def __enter__(self):",
            "        out = []",
            "        for e in self._ctx.__enter__():",
            "            if e.name == 'mounted':",
            "                st = e.stat(follow_symlinks=False)",
            "                out.append(FakeEntry(e, fake_dev=st.st_dev + 999))",
            "            else:",
            "                out.append(FakeEntry(e))",
            "        return out",
            "    def __exit__(self, *exc):",
            "        return self._ctx.__exit__(*exc)",
            "os.scandir = FakeScandir",
            "os.cpu_count = lambda: 4",
            "tripwire.verify_v2(root, blob)",
        ])
        proc = subprocess.run(
            [sys.executable, "-I", "-c", script],
            capture_output=True,
            text=True,
            timeout=15,
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("mount point", proc.stderr)
        self.assertIn("mounted", proc.stderr)


if __name__ == "__main__":
    unittest.main()
