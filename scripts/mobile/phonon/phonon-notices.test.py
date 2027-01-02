import pathlib
import runpy
import subprocess
import unittest
from unittest.mock import call, patch

notices = runpy.run_path(str(pathlib.Path(__file__).with_name("phonon-notices.py")))
git = notices["git"]
runtime_closure = notices["runtime_closure"]


def package(name, kind="lib"):
    return {"id": name, "name": name, "version": "1.0.0", "targets": [{"kind": [kind]}]}


def node(name, *deps):
    return {"id": name, "deps": [{"pkg": dep, "dep_kinds": [{"kind": kind}]} for dep, kind in deps]}


class RuntimeClosure(unittest.TestCase):
    def test_proc_macros_and_what_only_they_need_are_left_out(self):
        metadata = {
            "workspace_members": ["app"],
            "packages": [package("app"), package("runtime"), package("shared"), package("derive", "proc-macro"),
                         package("macro-only"), package("build-only"), package("other-target")],
            "resolve": {"nodes": [
                node("app", ("runtime", None), ("derive", None), ("build-only", "build"), ("other-target", None)),
                node("runtime", ("shared", None)),
                node("derive", ("macro-only", None), ("shared", None)),
                node("shared"), node("macro-only"), node("build-only"), node("other-target"),
            ]},
        }
        linked = {(name, "1.0.0") for name in ("app", "runtime", "shared", "derive", "macro-only", "build-only")}
        self.assertEqual(runtime_closure(metadata, linked), {(name, "1.0.0") for name in ("app", "runtime", "shared")})


class GitRetries(unittest.TestCase):
    @patch("time.sleep")
    @patch("subprocess.run")
    def test_fetch_and_lazy_blob_reads_recover(self, run, sleep):
        for operation in ("fetch", "show", "ls-tree"):
            with self.subTest(operation=operation):
                run.reset_mock()
                sleep.reset_mock()
                run.side_effect = [
                    subprocess.TimeoutExpired("git", 60),
                    subprocess.CompletedProcess("git", 128, stderr=b"network error"),
                    subprocess.CompletedProcess("git", 0, stdout=b"license"),
                ]
                self.assertEqual(git("repo", operation, "ref"), b"license")
                command = ["git", "-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=20", "-C", "repo", operation, "ref"]
                self.assertEqual(run.call_args_list, [call(command, capture_output=True, timeout=60)] * 3)
                self.assertEqual(sleep.call_args_list, [call(1), call(2)])

    @patch("time.sleep")
    @patch("subprocess.run")
    def test_failed_fetch_keeps_the_git_error(self, run, sleep):
        run.return_value = subprocess.CompletedProcess("git", 128, stderr=b"connection reset")
        with self.assertRaisesRegex(ValueError, "connection reset"):
            git("repo", "fetch", "origin")
        self.assertEqual(run.call_count, 4)
        self.assertEqual(sleep.call_count, 3)

    @patch("time.sleep")
    @patch("subprocess.run")
    def test_final_timeout_surfaces_after_three_retries(self, run, sleep):
        run.side_effect = subprocess.TimeoutExpired("git", 60)
        with self.assertRaises(subprocess.TimeoutExpired):
            git("repo", "show", "ref:LICENSE")
        self.assertEqual(run.call_count, 4)
        self.assertEqual(sleep.call_args_list, [call(1), call(2), call(4)])


if __name__ == "__main__":
    unittest.main()
