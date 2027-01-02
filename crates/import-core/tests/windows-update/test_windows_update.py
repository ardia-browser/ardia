import base64
import concurrent.futures
import json
import os
import pathlib
import platform
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest

HERE = pathlib.Path(__file__).resolve().parent
CORE = HERE.parents[3]
REPO = HERE.parents[3]
HOSTILE = REPO / 'tools/checks/security/hostile-inputs.mjs'
VECTORS = json.loads((HERE.parent / 'update-vectors.json').read_text(encoding='utf-8'))
REQUIRED = os.environ.get('ARDIA_REQUIRE_WINDOWS_CROSSCHECK') == '1'
SPKI_PREFIX = bytes.fromhex('302a300506032b6570032100')
WINDOWS = VECTORS['windows']
PUBLISHED_UNDER = 'https://github.com/ardia-browser/ardia/releases/download/'
MAX_ARGUMENT = 65536


def unavailable(why):
    if REQUIRED:
        raise AssertionError(f'{why}, and ARDIA_REQUIRE_WINDOWS_CROSSCHECK=1 asks for the cross-check')
    raise unittest.SkipTest(why)


def expected(case, implementation, field):
    return case.get(implementation, case[field])


def public_pem(key_hex):
    der = SPKI_PREFIX + bytes.fromhex(key_hex)
    return f'-----BEGIN PUBLIC KEY-----\n{base64.b64encode(der).decode()}\n-----END PUBLIC KEY-----\n'


def rust_tool(name):
    found = shutil.which(name)
    if found:
        return found
    installed = pathlib.Path.home() / '.cargo/bin' / name
    return str(installed) if os.access(installed, os.X_OK) else None


def cargo_target_dir():
    return pathlib.Path(os.environ.get('CARGO_TARGET_DIR') or 'target')


def verifier_binary():
    cargo = rust_tool('cargo')
    if cargo is None:
        unavailable('cargo is unavailable to build ardia-update-verify')
    if sys.platform == 'linux' and platform.machine() in ('x86_64', 'amd64') and rust_tool('rustup') is not None:
        built = subprocess.run(['bash', str(REPO / 'scripts/build/linux/update-verify.sh')], cwd=CORE,
                               capture_output=True, text=True, timeout=900)
        if built.returncode != 0:
            raise AssertionError(built.stderr)
        return pathlib.Path(built.stdout.strip())
    built = subprocess.run([cargo, 'build', '--locked', '--release', '--quiet', '-p', 'update-verify'], cwd=CORE,
                           capture_output=True, text=True, timeout=900)
    if built.returncode != 0:
        raise AssertionError(built.stderr)
    return CORE / cargo_target_dir() / 'release' / ('ardia-update-verify.exe' if os.name == 'nt' else 'ardia-update-verify')


def verdict(binary, manifest, signature, key, published_under, cpu, current_build):
    result = subprocess.run([str(binary), 'windows-manifest', '--key', str(key), '--manifest', str(manifest),
                             '--signature', str(signature), '--published-under', published_under, '--cpu', cpu,
                             '--current-build', str(current_build)], capture_output=True, timeout=60)
    lines = result.stdout.decode('utf-8', 'replace').splitlines()
    return (lines[-1] if lines else ''), result.returncode


def passable(value):
    if len(value) > MAX_ARGUMENT or '\0' in value:
        return False
    try:
        os.fsencode(value)
    except UnicodeError:
        return False
    return True


SIGNING_DRIVER = r'''
import { generateKeyPairSync, sign } from "node:crypto";
import { readFileSync } from "node:fs";
const manifests = JSON.parse(readFileSync(process.argv[2], "utf8")).map((hex) => Buffer.from(hex, "hex"));
const { privateKey, publicKey } = generateKeyPairSync("ed25519");
console.log(JSON.stringify({
  publicKey: publicKey.export({ format: "der", type: "spki" }).subarray(12).toString("hex"),
  signatures: manifests.map((manifest) => sign(null, manifest, privateKey).toString("hex")),
}));
'''


class WindowsUpdateParityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory(prefix='ardia-windows-update-')
        cls.dir = pathlib.Path(cls.scratch.name)
        cls.files = []
        for index, case in enumerate(WINDOWS):
            manifest = cls.dir / f'{index}.json'
            signature = cls.dir / f'{index}.sig'
            key = cls.dir / f'{index}.pem'
            manifest.write_bytes(case['manifest'].encode())
            signature.write_bytes(bytes.fromhex(case['signature']))
            key.write_text(public_pem(case['publicKey']))
            cls.files.append((manifest, signature, key))

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def verifier(self):
        if not hasattr(type(self), 'binary'):
            type(self).binary = verifier_binary()
        return type(self).binary

    def test_the_windows_verifier_matches_every_shared_vector(self):
        binary = self.verifier()
        for case, (manifest, signature, key) in zip(WINDOWS, self.files):
            line, status = verdict(binary, manifest, signature, key, case['publishedUnder'], case['cpu'],
                                   case['currentBuild'])
            want = expected(case, 'helper', 'outcome')
            if 'error' in want:
                self.assertEqual((line, status), (f'failed {want["error"]}', 1), case['name'])
            else:
                self.assertEqual(
                    (line, status),
                    (f'ok {want["version"]} {want["build"]} {want["url"]} {want["sha256"]} {want["bytes"]}', 0),
                    case['name'],
                )

    def test_no_hostile_string_passes_the_windows_verifier(self):
        node = shutil.which('node')
        if node is None:
            unavailable('node is unavailable to read tools/checks/security/hostile-inputs.mjs')
        listed = subprocess.run([node, '--input-type=module', '-e',
                                 f'import {{ HOSTILE_STRINGS }} from {json.dumps(HOSTILE.as_uri())};'
                                 'process.stdout.write(JSON.stringify(HOSTILE_STRINGS));'],
                                capture_output=True, text=True, timeout=120)
        self.assertEqual(listed.returncode, 0, listed.stderr)
        hostile = json.loads(listed.stdout)
        self.assertGreater(len(hostile), 50)
        base_case = next(case for case in WINDOWS if case['name'] == 'x64 install, both CPUs')
        base_obj = json.loads(base_case['manifest'])
        forged = []
        for entry in hostile:
            value = entry['value']
            forged += [
                (entry['id'], 'raw', value),
                (entry['id'], 'version', json.dumps({**base_obj, 'version': value})),
                (entry['id'], 'url', json.dumps({**base_obj, 'x64': {**base_obj['x64'], 'url': value}})),
                (entry['id'], 'url_suffix', json.dumps({**base_obj, 'x64': {**base_obj['x64'], 'url': f'{PUBLISHED_UNDER}windows-alpha/{value}.exe'}})),
                (entry['id'], 'sha256', json.dumps({**base_obj, 'x64': {**base_obj['x64'], 'sha256': value}})),
                (entry['id'], 'key', json.dumps({**base_obj, value: 1})),
            ]
        encoded = [text.encode('utf-8', 'surrogatepass') for _, _, text in forged]
        hexes = self.dir / 'hostile.json'
        hexes.write_text(json.dumps([manifest.hex() for manifest in encoded]))
        script = self.dir / 'sign.mjs'
        script.write_text(SIGNING_DRIVER)
        signed = subprocess.run([node, str(script), str(hexes)], capture_output=True, text=True, timeout=300)
        self.assertEqual(signed.returncode, 0, signed.stderr)
        signed = json.loads(signed.stdout)
        key = self.dir / 'hostile.pem'
        key.write_text(public_pem(signed['publicKey']))
        binary = self.verifier()
        self.assertEqual(len(encoded), len(forged))
        self.assertEqual(len(signed['signatures']), len(forged))
        workers = min(8, os.cpu_count() or 4)
        local = threading.local()
        slots = iter(range(workers))
        slots_lock = threading.Lock()

        def thread_files():
            pair = getattr(local, 'pair', None)
            if pair is None:
                with slots_lock:
                    slot = next(slots)
                pair = (self.dir / f'hostile-{slot}.json.body', self.dir / f'hostile-{slot}.json.sig')
                local.pair = pair
            return pair

        def check_forged(item):
            (name, field, _), body, sig = item
            manifest, signature = thread_files()
            manifest.write_bytes(body)
            signature.write_bytes(bytes.fromhex(sig))
            line, status = verdict(binary, manifest, signature, key, PUBLISHED_UNDER, 'x64', 59)
            if field == 'url_suffix' and status == 0:
                tokens = line.split(' ')
                if len(tokens) != 6:
                    return ('len', f'{name} as {field}: {line}', len(tokens), 6)
                if not tokens[3].startswith(f'{PUBLISHED_UNDER}windows-alpha/'):
                    return ('prefix', f'{name}: {tokens[3]}', tokens[3], f'{PUBLISHED_UNDER}windows-alpha/')
                if not tokens[3].endswith('.exe'):
                    return ('suffix', f'{name}: {tokens[3]}', tokens[3], '.exe')
                suffix = tokens[3][len(f'{PUBLISHED_UNDER}windows-alpha/'):-4]
                return ('regex', f'{name}: {tokens[3]}', suffix, r'^[0-9A-Za-z][0-9A-Za-z._+-]*$')
            if (line, status) != ('failed manifest', 1):
                return ('eq', f'{name} as {field}', (line, status), ('failed manifest', 1))
            return None

        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            for failure in pool.map(check_forged, zip(forged, encoded, signed['signatures'])):
                if failure is None:
                    continue
                kind, label, got, want = failure
                if kind == 'regex':
                    self.assertRegex(got, want, label)
                elif kind == 'prefix':
                    self.assertTrue(got.startswith(want), label)
                elif kind == 'suffix':
                    self.assertTrue(got.endswith(want), label)
                else:
                    self.assertEqual(got, want, label)
        good = self.files[WINDOWS.index(base_case)]
        self.assertEqual(verdict(binary, *good, PUBLISHED_UNDER, 'x64', 59)[1], 0)
        passable_entries = [entry for entry in hostile if passable(entry['value'])]

        def check_args(entry):
            value = entry['value']
            for field, args, want in [('--published-under', (value, 'x64', 59), ('failed manifest', 1)),
                                      ('--cpu', (PUBLISHED_UNDER, value, 59), ('failed usage', 2)),
                                      ('--current-build', (PUBLISHED_UNDER, 'x64', value), ('failed usage', 2))]:
                got = verdict(binary, *good, *args)
                if got != want:
                    return (f'{entry["id"]} as {field}', got, want)
            return None

        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:
            for failure in pool.map(check_args, passable_entries):
                if failure is not None:
                    label, got, want = failure
                    self.assertEqual(got, want, label)

    def test_windows_vectors_cover_every_expected_outcome(self):
        outcomes = {c['outcome'].get('error', 'ok') for c in WINDOWS}
        self.assertEqual(outcomes, {'ok', 'tooLarge', 'manifest', 'signature', 'notNewer', 'kind'})


if __name__ == '__main__':
    unittest.main()
