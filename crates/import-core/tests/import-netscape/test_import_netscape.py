import atexit
import concurrent.futures
import html
import json
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[3]
CORE = HERE.parents[3]
VECTORS = HERE.parent / 'import-netscape-vectors.json'
HOSTILE = REPO / 'tools/checks/security/hostile-inputs.mjs'
LINUX_SOURCE = REPO / 'engine/linux/src'
LINUX_SHIM = REPO / 'engine/linux/tests/fixtures/import_base.h'
REQUIRED = set(filter(None, os.environ.get('ARDIA_REQUIRE_IMPORT_CROSSCHECK', '').split(',')))
WHITE_SPACE = set('\t\n\v\f\r \x85\xa0     　') | {chr(c) for c in range(0x2000, 0x200b)}
PLATFORMS = {'swift', 'linux'}
CROSSCHECKS = {'rust', 'linux'}

sys.path.insert(0, str(HERE))
from materialize import materialize, shape, same


def unavailable(platform_name, why):
    if platform_name in REQUIRED:
        raise AssertionError(f'{why}, and ARDIA_REQUIRE_IMPORT_CROSSCHECK asks for {platform_name}')
    raise unittest.SkipTest(why)


def cases():
    return json.loads(VECTORS.read_text(encoding='utf-8'))['cases']


def comparable(answer, expected):
    if 'shape' in expected and 'ok' in answer:
        return {'shape': shape(answer['ok'])}
    return answer


def from_c_abi(answer):
    if isinstance(answer.get('error'), dict):
        return {'error': answer['error']['code']}
    return answer


class CrossCheck:
    platform = None

    def command(self, path):
        raise NotImplementedError

    def _run_case(self, spec):
        with tempfile.TemporaryDirectory(prefix='ardia-import-netscape-') as scratch:
            path = pathlib.Path(scratch) / 'bookmarks.html'
            path.write_bytes(materialize(spec))
            done = subprocess.run(self.command(path), capture_output=True, timeout=900)
        return done.returncode, done.stdout, done.stderr

    def _decode_case(self, result):
        returncode, stdout, stderr = result
        if returncode < 0:
            return {'error': 'crashed'}
        self.assertEqual(returncode, 0, stderr.decode(errors='replace')[-4000:])
        return json.loads(stdout)

    def answer(self, spec):
        return self._decode_case(self._run_case(spec))

    def test_every_vector_matches_this_platforms_recorded_answer(self):
        all_cases = cases()
        workers = max(1, min(len(all_cases), max(1, os.cpu_count() or 1), 16))
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [pool.submit(self._run_case, case['file']) for case in all_cases]
        for case, future in zip(all_cases, futures):
            with self.subTest(case['name']):
                want = case.get('platforms', {}).get(self.platform, case['expect'])
                got = comparable(self._decode_case(future.result()), want)
                self.assertTrue(same(got, want), f'got {json.dumps(got)[:800]}, recorded {json.dumps(want)[:800]}')


_RUST_DRIVER = None


def build_rust_driver(scratch):
    compiler = shutil.which('cc') or shutil.which('clang')
    if compiler is None:
        unavailable('rust', 'cargo or a C compiler is unavailable')
    lib = CORE / (os.environ.get('CARGO_TARGET_DIR') or 'target') / 'release/libardia_import.a'
    if not (os.environ.get('ARDIA_IMPORT_FFI_PREBUILT') == '1' and lib.is_file()):
        cargo = shutil.which('cargo')
        if cargo is None:
            unavailable('rust', 'cargo or a C compiler is unavailable')
        built = subprocess.run([cargo, 'build', '--locked', '--release', '-p', 'import-ffi'], cwd=CORE,
                               capture_output=True, text=True, timeout=900)
        if built.returncode != 0:
            raise AssertionError(built.stderr[-4000:])
    binary = pathlib.Path(scratch) / 'netscape-bookmarks'
    extra = ['-lpthread', '-ldl', '-lm'] if platform.system() == 'Linux' else []
    linked = subprocess.run([compiler, '-std=c11', '-Wall', '-Wextra', '-Werror', '-pedantic', '-I', str(CORE / 'crates/engine-ffi/include'),
                             str(HERE / 'driver.c'), str(lib), *extra,
                             '-o', str(binary)], capture_output=True, text=True, timeout=300)
    if linked.returncode != 0:
        raise AssertionError(linked.stderr[-4000:])
    return binary


def cached_rust_driver():
    global _RUST_DRIVER
    if _RUST_DRIVER is None:
        scratch = tempfile.TemporaryDirectory(prefix='ardia-import-netscape-rust-')
        try:
            binary = build_rust_driver(scratch.name)
        except BaseException:
            scratch.cleanup()
            raise
        atexit.register(scratch.cleanup)
        _RUST_DRIVER = (scratch, binary)
    return _RUST_DRIVER[1]


class RustNetscapeBookmarksThroughTheCAbi(CrossCheck, unittest.TestCase):
    platform = 'rust'

    @classmethod
    def setUpClass(cls):
        cls.binary = cached_rust_driver()

    def command(self, path):
        return [str(self.binary), str(path)]

    def _decode_case(self, result):
        return from_c_abi(super()._decode_case(result))


class LinuxNetscapeBookmarks(CrossCheck, unittest.TestCase):
    platform = 'linux'

    @classmethod
    def setUpClass(cls):
        compiler = shutil.which('clang++') or shutil.which('c++')
        if compiler is None:
            unavailable('linux', 'a C++ compiler is unavailable')
        cls.scratch = tempfile.TemporaryDirectory(prefix='ardia-import-netscape-linux-')
        try:
            root = pathlib.Path(cls.scratch.name)
            (root / 'include/base').mkdir(parents=True)
            shutil.copy(LINUX_SHIM, root / 'include/import_base.h')
            (root / 'include/base/values.h').write_text('#include "import_base.h"\n')
            cls.binary = root / 'netscape-bookmarks'
            sanitize = ['-fsanitize=address,undefined', '-fno-omit-frame-pointer'] if platform.system() == 'Linux' else []
            sources = [
                (LINUX_SOURCE / 'ardia/linux/ac_linux_import_formats.cc', root / 'ac_linux_import_formats.o'),
                (HERE / 'linux.cc', root / 'linux.o'),
            ]

            def compile_one(pair):
                src, obj = pair
                return subprocess.run(
                    [compiler, '-std=c++20', '-O1', '-Wall', '-Wextra', '-Werror', *sanitize,
                     '-I', str(root / 'include'), '-I', str(LINUX_SOURCE), '-c', str(src), '-o', str(obj)],
                    capture_output=True, text=True, timeout=600,
                )

            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                compiled = list(pool.map(compile_one, sources))
            for done in compiled:
                if done.returncode != 0:
                    raise AssertionError(done.stderr[-4000:])
            linked = subprocess.run(
                [compiler, *sanitize, *(str(obj) for _, obj in sources), '-o', str(cls.binary)],
                capture_output=True, text=True, timeout=600,
            )
            if linked.returncode != 0:
                raise AssertionError(linked.stderr[-4000:])
        except BaseException:
            cls.scratch.cleanup()
            raise

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def command(self, path):
        return [str(self.binary), str(path)]


def trimmed(text):
    start, end = 0, len(text)
    while start < end and text[start] in WHITE_SPACE:
        start += 1
    while end > start and text[end - 1] in WHITE_SPACE:
        end -= 1
    return text[start:end]


def escaped(text):
    return ''.join(f'&#x{ord(c):X};' if 0xD800 <= ord(c) <= 0xDFFF else html.escape(c, quote=True) for c in text)


def received(text):
    return ''.join(f'&#x{ord(c):X};' if 0xD800 <= ord(c) <= 0xDFFF else c for c in text)


def seconds(raw):
    text = raw.strip(' \t\n\r\f\v')
    if not re.fullmatch(r'-?[0-9]+', text):
        return None
    value = int(text)
    return float(value) * 1000.0 if 0 < value < 2 ** 63 else None


def hostile_file(value):
    text = escaped(value)
    return ('<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p>\n'
            f'<DT><H3 ADD_DATE="{text}" ID="{text}">{text}</H3>\n<DL><p>\n'
            f'<DT><A HREF="https://kept.example/" ADD_DATE="{text}">{text}</A>\n'
            f'<DT><A HREF="{text}">url</A>\n'
            f'<DD>{text}\n'
            '<DT><A HREF="https://after.example/">after</A>\n'
            '</DL><p>\n</DL><p>\n')


def hostile_tree(value):
    def link(title, url, added=None):
        node = {'type': 'url', 'title': title, 'url': url}
        if added is not None:
            node['dateAdded'] = added
        return node

    text = trimmed(received(value))
    added = seconds(escaped(value))
    children = [link(text, 'https://kept.example/', added)]
    if text and not text.lower().startswith('place:'):
        children.append(link('url', text))
    children.append(link('after', 'https://after.example/'))
    folder = {'type': 'folder', 'title': text, 'children': children}
    if added is not None:
        folder['dateAdded'] = added
    return {'ok': {'type': 'folder', 'title': 'Bookmarks', 'children': [folder]}}


class HostileInputsThroughTheCAbi(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        node = shutil.which('node')
        if node is None:
            unavailable('rust', 'node is unavailable to read tools/checks/security/hostile-inputs.mjs')
        listed = subprocess.run([node, '--input-type=module', '-e',
                                 f'import {{ HOSTILE_VALUES }} from {json.dumps(HOSTILE.as_uri())};'
                                 'process.stdout.write(JSON.stringify(HOSTILE_VALUES.map(({ id, value }) => '
                                 '({ id, text: typeof value === "string" ? value : JSON.stringify(value) ?? "null" }))));'],
                                capture_output=True, text=True, timeout=120)
        if listed.returncode != 0:
            raise AssertionError(listed.stderr)
        cls.values = json.loads(listed.stdout)
        cls.binary = cached_rust_driver()

    def _run_hostile(self, entry):
        with tempfile.TemporaryDirectory(prefix='ardia-import-netscape-hostile-case-') as scratch:
            path = pathlib.Path(scratch) / 'bookmarks.html'
            path.write_bytes(hostile_file(entry['text']).encode())
            done = subprocess.run([str(self.binary), str(path)], capture_output=True, timeout=120)
        return done.returncode, done.stdout

    def test_every_hostile_value_reaches_the_tree_verbatim_or_not_at_all(self):
        self.assertGreater(len(self.values), 80)
        workers = max(1, min(len(self.values), max(1, os.cpu_count() or 1), 16))
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [pool.submit(self._run_hostile, entry) for entry in self.values]
        for entry, future in zip(self.values, futures):
            with self.subTest(entry['id']):
                returncode, stdout = future.result()
                self.assertEqual(returncode, 0)
                got = from_c_abi(json.loads(stdout))
                want = hostile_tree(entry['text'])
                self.assertTrue(same(got, want), f'got {json.dumps(got)[:600]}, want {json.dumps(want)[:600]}')


class CrossCheckRequests(unittest.TestCase):
    def test_every_required_cross_check_is_one_this_suite_runs(self):
        self.assertLessEqual(REQUIRED, CROSSCHECKS, f'ARDIA_REQUIRE_IMPORT_CROSSCHECK names {sorted(REQUIRED - CROSSCHECKS)}, which no test here runs')


class VectorsAreWellFormed(unittest.TestCase):
    def test_every_case_names_known_platforms_and_outcomes(self):
        names = set()
        for case in cases():
            self.assertNotIn(case['name'], names)
            names.add(case['name'])
            self.assertLessEqual(set(case['file']), {'text', 'hex', 'bom', 'padTo', 'nestedFolders', 'nestedLists',
                                                     'unclosedLists', 'links', 'insideFolders'})
            self.assertLessEqual(set(case.get('platforms', {})), PLATFORMS)
            for outcome in [case['expect'], *case.get('platforms', {}).values()]:
                self.assertEqual(len(outcome), 1)
                self.assertIn(next(iter(outcome)), {'ok', 'error', 'shape'})
            for name, outcome in case.get('platforms', {}).items():
                self.assertFalse(same(outcome, case['expect']), f'{case["name"]}: {name} repeats expect')


if __name__ == '__main__':
    unittest.main()
