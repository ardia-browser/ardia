import atexit
import concurrent.futures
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
VECTORS = HERE.parent / 'import-bookmarks-vectors.json'
HOSTILE = REPO / 'tools/checks/security/hostile-inputs.mjs'
WEBKIT_EPOCH_OFFSET_MICROS = 11644473600000000
REQUIRED = set(filter(None, os.environ.get('ARDIA_REQUIRE_IMPORT_CROSSCHECK', '').split(',')))
CROSSCHECKS = {'rust'}

sys.path.insert(0, str(HERE))
from materialize import materialize, shape, same


def unavailable(platform, why):
    if platform in REQUIRED:
        raise AssertionError(f'{why}, and ARDIA_REQUIRE_IMPORT_CROSSCHECK asks for {platform}')
    raise unittest.SkipTest(why)


def cases():
    return json.loads(VECTORS.read_text(encoding='utf-8'))['cases']


def comparable(answer, expected):
    if 'shape' in expected and 'ok' in answer:
        return {'shape': shape(answer['ok'])}
    return answer


class CrossCheck:
    platform = None

    def command(self, profile):
        raise NotImplementedError

    def _run_case(self, files):
        with tempfile.TemporaryDirectory(prefix='ardia-import-bookmarks-') as scratch:
            profile = pathlib.Path(scratch)
            for name, spec in files.items():
                (profile / name).write_bytes(materialize(spec))
            done = subprocess.run(self.command(profile), capture_output=True, timeout=600)
        return done.returncode, done.stdout, done.stderr

    def _decode_case(self, result):
        returncode, stdout, stderr = result
        self.assertEqual(returncode, 0, stderr.decode(errors='replace'))
        return json.loads(stdout)

    def answer(self, files):
        return self._decode_case(self._run_case(files))

    def test_every_vector_matches_this_platforms_recorded_answer(self):
        all_cases = cases()
        workers = max(1, min(len(all_cases), max(1, os.cpu_count() or 1), 16))
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [pool.submit(self._run_case, case['files']) for case in all_cases]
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
    binary = pathlib.Path(scratch) / 'chromium-bookmarks'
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
        scratch = tempfile.TemporaryDirectory(prefix='ardia-import-rust-')
        try:
            binary = build_rust_driver(scratch.name)
        except BaseException:
            scratch.cleanup()
            raise
        atexit.register(scratch.cleanup)
        _RUST_DRIVER = (scratch, binary)
    return _RUST_DRIVER[1]


def from_c_abi(answer):
    if isinstance(answer.get('error'), dict):
        return {'error': answer['error']['code']}
    return answer


class RustChromiumBookmarksThroughTheCAbi(CrossCheck, unittest.TestCase):
    platform = 'rust'

    @classmethod
    def setUpClass(cls):
        cls.binary = cached_rust_driver()

    def command(self, profile):
        return [str(self.binary), str(profile)]

    def _decode_case(self, result):
        return from_c_abi(super()._decode_case(result))


def webkit_date(value):
    if not isinstance(value, str) or not re.fullmatch(r'[+-]?[0-9]+', value):
        return None
    micros = int(value)
    if micros > 2 ** 63 - 1 or micros <= WEBKIT_EPOCH_OFFSET_MICROS:
        return None
    return (micros - WEBKIT_EPOCH_OFFSET_MICROS) / 1000


def has_lone_surrogate(value):
    if isinstance(value, str):
        return any(0xD800 <= ord(c) <= 0xDFFF for c in value)
    if isinstance(value, list):
        return any(map(has_lone_surrogate, value))
    if isinstance(value, dict):
        return any(has_lone_surrogate(k) or has_lone_surrogate(v) for k, v in value.items())
    return False


def hostile_file(fragment, value):
    keyed = f',{fragment}:1' if isinstance(value, str) else ''
    root_key = f',{fragment}:{{"type":"folder","children":[{{"type":"url","url":"https://root.example/"}}]}}' \
        if isinstance(value, str) and value not in ('bookmark_bar', 'other', 'synced') else ''
    return ('{"roots":{"bookmark_bar":{"type":"folder","name":' + fragment + ',"children":['
            '{"type":"url","name":' + fragment + ',"url":"https://kept.example/"},'
            '{"type":"url","name":"url","url":' + fragment + '},'
            '{"type":' + fragment + ',"name":"type","url":"https://type.example/"},'
            '{"type":"url","name":"date","url":"https://date.example/","date_added":' + fragment + '},'
            '{"type":"folder","name":"children","children":' + fragment + '},'
            '{"type":"url","name":"keyed","url":"https://keyed.example/"' + keyed + '}'
            ']}' + root_key + '}}')


def hostile_tree(value):
    def link(title, url, added=None):
        node = {'type': 'url', 'title': title, 'url': url}
        if added is not None:
            node['dateAdded'] = added
        return node

    text = value if isinstance(value, str) else None
    children = [link(text or '', 'https://kept.example/')]
    if text:
        children.append(link('url', text))
    if text == 'url':
        children.append(link('type', 'https://type.example/'))
    elif text == 'folder':
        children.append({'type': 'folder', 'title': 'type', 'children': []})
    children.append(link('date', 'https://date.example/', webkit_date(value)))
    children.append({'type': 'folder', 'title': 'children', 'children': []})
    children.append(link('keyed', 'https://keyed.example/'))
    bar = {'type': 'folder', 'title': text or 'Bookmarks Bar', 'children': children, 'role': 'toolbar'}
    return {'ok': {'type': 'folder', 'title': 'Bookmarks', 'children': [bar]}}


class HostileInputsThroughTheCAbi(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        node = shutil.which('node')
        if node is None:
            unavailable('rust', 'node is unavailable to read tools/checks/security/hostile-inputs.mjs')
        listed = subprocess.run([node, '--input-type=module', '-e',
                                 f'import {{ HOSTILE_VALUES }} from {json.dumps(HOSTILE.as_uri())};'
                                 'process.stdout.write(JSON.stringify(HOSTILE_VALUES.map(({ id, value }) => '
                                 '({ id, json: JSON.stringify(value) ?? "null" }))));'],
                                capture_output=True, text=True, timeout=120)
        if listed.returncode != 0:
            raise AssertionError(listed.stderr)
        cls.values = json.loads(listed.stdout)
        cls.binary = cached_rust_driver()

    def _run_hostile(self, entry):
        value = json.loads(entry['json'])
        with tempfile.TemporaryDirectory(prefix='ardia-import-hostile-case-') as profile:
            (pathlib.Path(profile) / 'Bookmarks').write_bytes(hostile_file(entry['json'], value).encode())
            done = subprocess.run([str(self.binary), profile], capture_output=True, timeout=120)
        return value, done.returncode, done.stdout

    def test_every_hostile_value_reaches_the_tree_verbatim_or_not_at_all(self):
        self.assertGreater(len(self.values), 80)
        workers = max(1, min(len(self.values), max(1, os.cpu_count() or 1), 16))
        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            futures = [pool.submit(self._run_hostile, entry) for entry in self.values]
        for entry, future in zip(self.values, futures):
            with self.subTest(entry['id']):
                value, returncode, stdout = future.result()
                self.assertEqual(returncode, 0)
                got = from_c_abi(json.loads(stdout))
                want = {'error': 'unreadable'} if has_lone_surrogate(value) else hostile_tree(value)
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
            self.assertLessEqual(set(case['files']), {'Bookmarks', 'AccountBookmarks'})
            self.assertLessEqual(set(case.get('platforms', {})), {'swift', 'linux'})
            for outcome in [case['expect'], *case.get('platforms', {}).values()]:
                self.assertEqual(len(outcome), 1)
                self.assertIn(next(iter(outcome)), {'ok', 'error', 'shape'})


if __name__ == '__main__':
    unittest.main()
