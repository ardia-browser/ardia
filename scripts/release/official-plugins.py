#!/usr/bin/env python3
import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HISTORY = ROOT / "apps/browser/official-plugins-history.json"
BOOTSTRAP = ROOT / "apps/server/src/marketplace/official-bootstrap.json"
SIGNATURE_HEADER = "x-ardia-catalog-signature"
DOMAIN_SEPARATOR = b"ardia-marketplace-v1\0"
ED25519_SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")
KEY_HEX = re.compile(r"^[0-9a-f]{64}$")
FETCHED_ERA_MARKER = "packages/shell/ios/PluginCore/OfficialInstaller.swift"
INSTALLER = ROOT / "apps/cli/install.sh"
DEFAULT_MARKETPLACE_URL = "https://ardia.dev/api/plugins/v1/official/catalog.json"
MARKETPLACE_URL_ENV = "ARDIA_RELEASE_MARKETPLACE_URL"
PINNED_AT_TAG = ("apps/browser/official-plugins.json", "apps/server/src/marketplace/official-bootstrap.json")
NAME = re.compile(r"^[a-z0-9][a-z0-9-]{0,63}$")
VERSION = re.compile(r"^[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,4}(-[a-z]{1,16}\.[0-9]{1,4})?$")
SHA = re.compile(r"^[0-9a-f]{64}$")
FILE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
RELEASE = re.compile(r"^https://github\.com/[A-Za-z0-9-]+/[A-Za-z0-9._-]+/releases/download/[A-Za-z0-9._-]+$")
RELEASE_PAGE = re.compile(r"^(https://github\.com/[A-Za-z0-9-]+/[A-Za-z0-9._-]+/releases)/tag/([A-Za-z0-9._-]+)/?$")
ARTIFACTS = {
    "macos-arm64": "the plugin folder Ardia fetches on Install on macOS",
    "macos-x64": "the plugin folder Ardia fetches on Install on Intel macOS",
    "linux-x64": "the plugin folder Ardia fetches on Install on Linux",
    "linux-arm64": "the plugin folder Ardia fetches on Install on ARM Linux",
    "windows-x64": "the plugin folder Ardia fetches on Install on Windows",
    "windows-arm64": "the plugin folder Ardia fetches on Install on ARM Windows",
    "linux-x64-standalone": "the standalone command's tarball the Linux package bundles",
    "installer": "install.sh",
}
PLUGIN_FOLDERS = {"macos-arm64", "macos-x64", "linux-x64", "linux-arm64", "windows-x64", "windows-arm64"}
STANDALONE = "linux-x64-standalone"
LIMIT = 512 * 1024 * 1024
CATALOG_LIMIT = 4 * 1024 * 1024
KNOWN_LEGACY_ROOTS = {"Library/Application Support/Ardia/CLI"}
COMPONENT = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")
ANCHOR = re.compile(r"^[A-Za-z][A-Za-z0-9]{0,39}$")
REGISTRY_VERSION = 1
DESCRIPTION = """Reads and verifies official plugins from the bootstrap pin (apps/server/src/marketplace/official-bootstrap.json),
an explicit --pin JSON file, or a --marketplace-url catalog whose Ed25519 signature must verify against the bootstrap's
officialKeys.
Every byte a script takes from a release or direct artifact URL goes through fetch(), which refuses an artifact whose
SHA-256 doesn't match the catalog, a plugin folder that isn't <name>/ with its plugin.json, and a standalone command
that isn't ardia-cli-<version>/.

  check                         the catalog is well formed, and apps/cli/install.sh is the pinned installer
  published <name> <artifact>   exits 0 when that artifact has a pinned SHA-256, 1 while it isn't published yet
  describe                      one provenance line per pinned plugin: name, version and the macOS folder's SHA-256
  fetch <name> <artifact> <out> one pinned artifact (macos-arm64, linux-x64, linux-x64-standalone or installer), verified
  fixtures <out dir>            every published macos-arm64 artifact, verified, under its own file name
  signed-pin                    prints the catalog payload with trusted historical artifacts and bundled digests
  history-check                 checks official-plugins-history.json against every v* tag
  registry                      prints the program registry (reserved names, legacy installs) implied by the catalog
  verify-registry <json>        checks a recorded registry against the catalog
  freeze <out>                  writes the verified catalog once, so a release reads the same pin from export to verify;
                                a --marketplace-url catalog must match the bootstrap pin's versions and SHA-256s
  verify-signature <payload> <signature> <keys json>  checks one signed catalog against a key ring
  pin <name> <version>          writes the SHA-256s of <version>'s artifacts into --pin (default: the bootstrap pin)
  linux-cli <app version> <out> the pinned linux-x64-standalone ardia command, verified and renamed ardia-cli-<app version>

--marketplace-url <url> reads the official catalog from a marketplace server (or set ARDIA_RELEASE_MARKETPLACE_URL;
the app's runtime ARDIA_MARKETPLACE_URL is never read). With neither, the bootstrap pin is the catalog.
--from <dir> reads artifacts from a folder instead of the upstream release or direct URL."""


def fail(message):
    sys.exit(f"official-plugins: {message}")


def is_allowed_url(raw):
    if not isinstance(raw, str):
        return False
    parsed = urllib.parse.urlparse(raw)
    if parsed.scheme == "https" and parsed.hostname:
        return True
    if parsed.scheme == "http" and parsed.hostname in ("127.0.0.1", "localhost", "::1"):
        return True
    return False


def read_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        fail(f"{path} can't be read: {error}")


def unwrap(doc):
    if isinstance(doc, dict) and "catalog" in doc and "officialKeys" in doc:
        return doc["catalog"]
    return doc


def official_keys(bootstrap=BOOTSTRAP):
    keys = {}
    for entry in read_json(bootstrap).get("officialKeys", []):
        key_id, key_hex = entry.get("keyId"), entry.get("publicKeyHex")
        if not isinstance(key_id, str) or not key_id or not isinstance(key_hex, str) or not KEY_HEX.match(key_hex):
            fail(f"{bootstrap}: officialKeys entries need a keyId and a 64-hex publicKeyHex")
        keys[key_id] = key_hex
    return keys


def public_key_pem(key_hex):
    der = ED25519_SPKI_PREFIX + bytes.fromhex(key_hex)
    return "-----BEGIN PUBLIC KEY-----\n" + base64.b64encode(der).decode("ascii") + "\n-----END PUBLIC KEY-----\n"


NODE_VERIFY = """
const { createPublicKey, verify } = require("node:crypto");
const { readFileSync } = require("node:fs");
const [pem, message, signature] = process.argv.slice(1).map((p) => readFileSync(p));
process.exit(verify(null, message, createPublicKey(pem), Buffer.from(signature.toString("utf8").trim(), "base64")) ? 0 : 1);
"""


def openssl_3():
    try:
        shown = subprocess.run(["openssl", "version"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return False
    found = re.match(r"^OpenSSL (\d+)\.", shown.strip())
    return bool(found) and int(found.group(1)) >= 3


def ed25519_verify(key_hex, message, signature_b64):
    try:
        signature = base64.b64decode(signature_b64.strip(), validate=True)
    except ValueError:
        return False
    if len(signature) != 64:
        return False
    with tempfile.TemporaryDirectory() as scratch:
        pem, msg, sig, raw = (Path(scratch) / n for n in ("key.pem", "message", "signature", "signature.bin"))
        pem.write_text(public_key_pem(key_hex), encoding="ascii")
        msg.write_bytes(message)
        sig.write_text(signature_b64.strip(), encoding="ascii")
        raw.write_bytes(signature)
        if shutil.which("node"):
            return subprocess.run(["node", "-e", NODE_VERIFY, str(pem), str(msg), str(sig)], capture_output=True).returncode == 0
        if shutil.which("openssl"):
            if not openssl_3():
                fail("verifying the catalog's Ed25519 signature needs node or OpenSSL 3 (openssl pkeyutl -rawin); install node or put OpenSSL 3 first on PATH")
            return subprocess.run(["openssl", "pkeyutl", "-verify", "-pubin", "-inkey", str(pem), "-rawin", "-in", str(msg), "-sigfile", str(raw)], capture_output=True).returncode == 0
    fail("neither node nor openssl is available to verify the catalog's Ed25519 signature")


def envelope_problems(pin, now=None):
    if not isinstance(pin, dict):
        return ["the catalog isn't an object"]
    problems = []
    if pin.get("tier") != "official":
        problems.append("tier must be official")
    if pin.get("schemaVersion") != 1:
        problems.append("schemaVersion must be 1")
    seq = pin.get("seq")
    if not isinstance(seq, int) or isinstance(seq, bool) or seq < 1:
        problems.append("seq must be a positive integer")
    expires = pin.get("expiresAt")
    try:
        expiry = datetime.datetime.fromisoformat(expires.replace("Z", "+00:00")) if isinstance(expires, str) else None
    except ValueError:
        expiry = None
    if expiry is None or expiry.tzinfo is None:
        problems.append("expiresAt must be an ISO 8601 time with a zone")
    elif expiry <= (now or datetime.datetime.now(datetime.timezone.utc)):
        problems.append(f"the catalog expired at {expires}")
    revoked = pin.get("revoked", [])
    if not isinstance(revoked, list) or not all(isinstance(r, dict) and isinstance(r.get("sha256"), str) and SHA.match(r["sha256"]) for r in revoked):
        problems.append("revoked must be a list of {sha256}")
    return problems


def verify_signed(payload, signature_b64, keys):
    if not keys:
        fail("no officialKeys in apps/server/src/marketplace/official-bootstrap.json, so a network catalog can't be trusted; use the bootstrap pin or --pin")
    if not signature_b64:
        fail(f"the catalog has no {SIGNATURE_HEADER} header")
    try:
        pin = json.loads(payload.decode("utf-8"))
    except ValueError as error:
        fail(f"the catalog isn't JSON: {error}")
    key_id = pin.get("keyId") if isinstance(pin, dict) else None
    if key_id not in keys:
        fail(f"the catalog's keyId {key_id!r} isn't one of the officialKeys")
    if not ed25519_verify(keys[key_id], DOMAIN_SEPARATOR + payload, signature_b64):
        fail("the catalog's Ed25519 signature doesn't verify")
    problems = envelope_problems(pin)
    if problems:
        fail("; ".join(problems))
    return pin


def normalize(pin):
    for plugin in pin.get("plugins", []) if isinstance(pin, dict) else []:
        release = plugin.get("release") if isinstance(plugin, dict) else None
        page = RELEASE_PAGE.match(release) if isinstance(release, str) else None
        if page:
            plugin["release"] = f"{page.group(1)}/download/{page.group(2)}"
    return pin


def without_revoked(pin):
    revoked = {r["sha256"] for r in pin.get("revoked", []) if isinstance(r, dict)}
    if not revoked:
        return pin
    for plugin in pin.get("plugins", []):
        plugin["artifacts"] = {k: v for k, v in plugin.get("artifacts", {}).items() if v.get("sha256") not in revoked}
        trusted = plugin.get("trusted")
        if isinstance(trusted, dict) and isinstance(trusted.get("artifacts"), list):
            trusted["artifacts"] = [sha for sha in trusted["artifacts"] if sha not in revoked]
    return pin


def load_from_url(url, keys=None):
    if not is_allowed_url(url):
        fail(f"disallowed marketplace URL: {url}")
    try:
        with urllib.request.urlopen(url, timeout=30) as response:
            raw = response.read(CATALOG_LIMIT + 1)
            signature = response.headers.get(SIGNATURE_HEADER)
    except OSError as error:
        fail(f"{url} can't be read: {error}")
    if len(raw) > CATALOG_LIMIT:
        fail(f"{url} exceeds {CATALOG_LIMIT} bytes")
    pin = without_revoked(normalize(verify_signed(raw, signature, official_keys() if keys is None else keys)))
    problems = problems_of(pin)
    if problems:
        fail(f"{url}: " + "; ".join(problems))
    return pin


def load(path=None, marketplace_url=None):
    if path:
        pin = unwrap(read_json(path))
        source = str(path)
    elif marketplace_url:
        return load_from_url(marketplace_url)
    else:
        pin = unwrap(read_json(BOOTSTRAP))
        source = str(BOOTSTRAP.relative_to(ROOT))
    pin = without_revoked(normalize(pin))
    problems = problems_of(pin)
    if problems:
        fail(f"{source}: " + "; ".join(problems))
    return pin


def problems_of(pin):
    problems = []
    if not isinstance(pin, dict) or pin.get("version") != 1:
        return ["version must be 1"]
    names = set()
    legacy_programs = set()
    reserved_programs = set()
    for index, plugin in enumerate(pin.get("plugins", [])):
        where = f"plugins[{index}]"
        if not isinstance(plugin, dict):
            problems.append(f"{where} must be an object")
            continue
        name = plugin.get("name")
        if not isinstance(name, str) or not NAME.match(name) or name in names:
            problems.append(f"{where}.name must be a unique plugin name")
        names.add(name)
        for key in ("title", "blurb", "icon"):
            if not isinstance(plugin.get(key), str) or not plugin[key]:
                problems.append(f"{where}.{key} must be text")
        if not isinstance(plugin.get("version"), str) or not VERSION.match(plugin["version"]):
            problems.append(f"{where}.version must be a version")
        if "preselected" in plugin and plugin["preselected"] is not True:
            problems.append(f"{where}.preselected must be true or left out")
        aliases = plugin.get("anchorAliases", [])
        if not isinstance(aliases, list) or not all(isinstance(a, str) and ANCHOR.match(a) for a in aliases):
            problems.append(f"{where}.anchorAliases must be a list of Settings row names")
        reserved = plugin.get("reservedPrograms", [])
        if not isinstance(reserved, list) or not all(isinstance(r, str) and NAME.match(r) for r in reserved) or len(set(reserved)) != len(reserved):
            problems.append(f"{where}.reservedPrograms must be a list of distinct program names")
            reserved = []
        for program in reserved:
            if program in reserved_programs:
                problems.append(f"{where}.reservedPrograms: {program} is reserved by another plugin too")
            reserved_programs.add(program)
        example = plugin.get("example")
        if example is not None and not (isinstance(example, str) and 0 < len(example) <= 120 and example.isprintable()):
            problems.append(f"{where}.example must be a command of 1 to 120 printable characters")
        telemetry = plugin.get("telemetry")
        if telemetry is not None and not (
            isinstance(telemetry, dict) and set(telemetry) == {"title", "items"} and isinstance(telemetry["title"], str) and telemetry["title"]
            and isinstance(telemetry["items"], list) and telemetry["items"] and all(isinstance(i, str) and i for i in telemetry["items"])
        ):
            problems.append(f"{where}.telemetry must be {{title, items}} with text")
        legacy = plugin.get("legacyInstall")
        if legacy is not None:
            if not isinstance(legacy, dict) or set(legacy) != {"program", "root", "current"}:
                problems.append(f"{where}.legacyInstall must have program, root and current")
            else:
                if not isinstance(legacy["program"], str) or not NAME.match(legacy["program"]):
                    problems.append(f"{where}.legacyInstall.program must be a program name")
                elif legacy["program"] not in reserved:
                    problems.append(f"{where}.legacyInstall.program {legacy['program']} must be one of its reservedPrograms")
                elif legacy["program"] in legacy_programs:
                    problems.append(f"{where}.legacyInstall.program {legacy['program']} is another plugin's legacy install too")
                else:
                    legacy_programs.add(legacy["program"])
                if legacy["root"] not in KNOWN_LEGACY_ROOTS:
                    problems.append(f"{where}.legacyInstall.root must be one of {', '.join(sorted(KNOWN_LEGACY_ROOTS))}")
                if not isinstance(legacy["current"], str) or not COMPONENT.match(legacy["current"]):
                    problems.append(f"{where}.legacyInstall.current must be one file name")
        release = plugin.get("release")
        has_valid_release = isinstance(release, str) and bool(RELEASE.match(release))
        if release is not None and not has_valid_release:
            problems.append(f"{where}.release must be a GitHub release download URL")
        artifacts = plugin.get("artifacts")
        if not isinstance(artifacts, dict) or not artifacts or not set(artifacts) <= set(ARTIFACTS):
            problems.append(f"{where}.artifacts must name some of {', '.join(ARTIFACTS)}")
            continue
        for key, artifact in artifacts.items():
            if not isinstance(artifact, dict) or not isinstance(artifact.get("file"), str) or not FILE.match(artifact["file"]):
                problems.append(f"{where}.artifacts.{key}.file must be a file name")
            elif artifact.get("sha256") is not None and not (isinstance(artifact["sha256"], str) and SHA.match(artifact["sha256"])):
                problems.append(f"{where}.artifacts.{key}.sha256 must be a SHA-256 or null (not published yet)")
            elif not has_valid_release and not is_allowed_url(artifact.get("url")):
                problems.append(f"{where}.artifacts.{key}.url must be an HTTPS URL when release is omitted")
    for index, soon in enumerate(pin.get("comingSoon", [])):
        if not isinstance(soon, dict) or not all(isinstance(soon.get(k), str) and soon[k] for k in ("name", "title", "blurb", "icon", "experiment")):
            problems.append(f"comingSoon[{index}] needs name, title, blurb, icon and experiment")
    return problems


def plugin_of(pin, name):
    for plugin in pin["plugins"]:
        if plugin["name"] == name:
            return plugin
    fail(f"{name} isn't pinned")


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def download(source, out):
    if is_allowed_url(source):
        with urllib.request.urlopen(source, timeout=120) as response, open(out, "wb") as handle:
            total = 0
            for chunk in iter(lambda: response.read(1 << 20), b""):
                total += len(chunk)
                if total > LIMIT:
                    fail(f"{source} is over {LIMIT} bytes")
                handle.write(chunk)
    else:
        path = Path(source)
        if not path.is_file() or path.is_symlink():
            fail(f"{source} isn't a file")
        shutil.copyfile(path, out)


def artifact_source(plugin, artifact, origin=None):
    if origin:
        return str(Path(origin) / artifact["file"])
    if artifact.get("url"):
        return artifact["url"]
    return f"{plugin['release']}/{artifact['file']}"


def fetch(plugin, key, out, origin=None):
    artifact = plugin["artifacts"].get(key)
    if artifact is None:
        fail(f"{plugin['name']} {plugin['version']} pins no {key} artifact")
    if artifact.get("sha256") is None:
        fail(f"{plugin['name']} {plugin['version']} has no SHA-256 for {artifact['file']}: publish it from its repo, then run official-plugins.py pin {plugin['name']} {plugin['version']}")
    source = artifact_source(plugin, artifact, origin)
    out = Path(out)
    partial = out.with_name(out.name + ".partial")
    download(source, partial)
    got = sha256_of(partial)
    if got != artifact["sha256"]:
        partial.unlink()
        fail(f"{artifact['file']} has SHA-256 {got}, not the pinned {artifact['sha256']}")
    problem = layout_problem(plugin, key, partial)
    if problem:
        partial.unlink()
        fail(f"{artifact['file']}, pinned as {plugin['name']}'s {key} ({ARTIFACTS[key]}), {problem}")
    os.replace(partial, out)
    return out


def layout_problem(plugin, key, path):
    if key in PLUGIN_FOLDERS:
        top = plugin["name"]
    elif key == STANDALONE:
        top = f"ardia-cli-{plugin['version']}"
    else:
        return None
    try:
        with tarfile.open(path, "r:gz") as archive:
            names = []
            manifest = None
            for member in archive:
                names.append(member.name)
                if key in PLUGIN_FOLDERS and member.name == f"{top}/plugin.json" and member.isfile():
                    manifest = archive.extractfile(member).read(1 << 20)
    except (OSError, tarfile.TarError) as error:
        return f"isn't a gzipped tar ({error})"
    outside = next((n for n in names if n.startswith("/") or ".." in n.split("/") or (n.rstrip("/") != top and not n.startswith(top + "/"))), None)
    if outside is not None:
        return f"has {outside!r} outside {top}/"
    if key not in PLUGIN_FOLDERS:
        return None
    if manifest is None:
        return f"has no {top}/plugin.json"
    try:
        declared = json.loads(manifest)
    except ValueError:
        return f"has a {top}/plugin.json that isn't JSON"
    if not isinstance(declared, dict):
        return f"has a {top}/plugin.json that isn't an object"
    if plugin.get("manifest") == 3 and (declared.get("manifest") != 3 or "id" not in declared):
        return f"has a {top}/plugin.json that isn't manifest 3 with an id, as the pin says"
    if declared.get("id", declared.get("name")) != plugin["name"] or declared.get("version") != plugin["version"]:
        return f"has a {top}/plugin.json that isn't {plugin['name']} {plugin['version']}"
    return None


def fixtures(pin, out, origin=None):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    for plugin in pin["plugins"]:
        artifact = plugin["artifacts"].get("macos-arm64")
        if not artifact or not artifact.get("sha256"):
            continue
        fetch(plugin, "macos-arm64", out / artifact["file"], origin)
        print(f"{plugin['name']} {plugin['version']}: {artifact['file']} verified")


def macos_plugins(pin):
    return [p for p in pin["plugins"] if (p["artifacts"].get("macos-arm64") or {}).get("sha256")]


def load_history(path=HISTORY):
    try:
        history = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        fail(f"{path} can't be read: {error}")
    if not isinstance(history, dict) or history.get("version") != 1 or not isinstance(history.get("plugins"), dict):
        fail(f"{path}: version must be 1 and plugins an object")
    for name, entries in history["plugins"].items():
        if not NAME.match(name) or not isinstance(entries, list):
            fail(f"{path}: plugins.{name} must be a list")
        for index, entry in enumerate(entries):
            where = f"{path}: plugins.{name}[{index}]"
            if not isinstance(entry, dict) or not isinstance(entry.get("release"), str) or not isinstance(entry.get("version"), str) or not VERSION.match(entry["version"]):
                fail(f"{where} needs release and version")
            if not isinstance(entry.get("artifact"), str) or not SHA.match(entry["artifact"]):
                fail(f"{where}.artifact must be a SHA-256")
            if "bundledDigest" in entry and not (isinstance(entry["bundledDigest"], str) and SHA.match(entry["bundledDigest"])):
                fail(f"{where}.bundledDigest must be a SHA-256")
    return history


def signed_pin(pin, history=None):
    signed = json.loads(json.dumps(pin))
    known = (history or {"plugins": {}})["plugins"]
    for plugin in signed["plugins"]:
        plugin["artifacts"] = {k: v for k, v in plugin["artifacts"].items() if v.get("sha256")}
        entries = known.get(plugin["name"], [])
        artifacts = sorted({e["artifact"] for e in entries})
        bundled = sorted({e["bundledDigest"] for e in entries if "bundledDigest" in e})
        if artifacts or bundled:
            plugin["trusted"] = {"artifacts": artifacts, "bundledDigests": bundled}
    return signed


def git(*args):
    return subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, text=True)


def history_check(pin, history):
    tags = [t for t in git("tag", "-l", "v*").stdout.split() if t]
    if not tags:
        fail("no v* tags here (a shallow clone?); fetch tags to check the history")
    problems = []
    known = history["plugins"]
    current = {plugin["name"] for plugin in pin["plugins"]}
    for tag in tags:
        shown = next((s for s in (git("show", f"{tag}:{path}") for path in PINNED_AT_TAG) if s.returncode == 0), None)
        if shown is None:
            continue
        try:
            pinned = unwrap(json.loads(shown.stdout))
        except ValueError:
            problems.append(f"{tag}: its pinned catalog isn't JSON")
            continue
        if not isinstance(pinned, dict):
            problems.append(f"{tag}: its pinned catalog isn't an object")
            continue
        fetched_era = (
            git("cat-file", "-e", f"{tag}:{FETCHED_ERA_MARKER}").returncode == 0
            or git("grep", "-q", "-F", '"$stages/gpui-archive.sh"', tag, "--", "scripts/release.sh").returncode == 0
        )
        for plugin in pinned.get("plugins", []):
            sha = ((plugin.get("artifacts") or {}).get("macos-arm64") or {}).get("sha256")
            if not sha or plugin.get("name") not in current:
                continue
            entry = next((e for e in known.get(plugin["name"], []) if e["release"] == tag), None)
            if entry is None:
                problems.append(f"{tag}: no history entry for {plugin['name']} {plugin.get('version')} ({sha})")
            elif entry["artifact"] != sha or entry["version"] != plugin.get("version"):
                problems.append(f"{tag}: {plugin['name']}'s entry says {entry['version']} {entry['artifact']}, the tag pins {plugin.get('version')} {sha}")
            elif not fetched_era and "bundledDigest" not in entry:
                problems.append(f"{tag}: bundled {plugin['name']} {plugin.get('version')}, so its entry needs the bundled copy's payload digest (plugin-digest.py on the shipped app's Contents/Resources/Plugins/{plugin['name']})")
    if problems:
        fail("official-plugins-history.json is behind the release tags:\n  " + "\n  ".join(problems))
    print(f"history: {sum(len(v) for v in known.values())} entries cover every pinned release tag")


def registry(pin):
    claims = {}
    legacy = []
    for plugin in macos_plugins(pin):
        for program in plugin.get("reservedPrograms", []):
            if program in claims:
                fail(f"{program} is reserved by both {claims[program]} and {plugin['name']}")
            claims[program] = plugin["name"]
        entry = plugin.get("legacyInstall")
        if entry:
            legacy.append({"owner": plugin["name"], "program": entry["program"], "root": entry["root"], "current": entry["current"]})
    return {"version": REGISTRY_VERSION, "claims": dict(sorted(claims.items())), "legacyInstalls": legacy}


def verify_registry(pin, recorded):
    expected = registry(pin)
    try:
        given = json.loads(recorded)
    except ValueError:
        fail("the recorded program registry isn't JSON")
    for plugin in macos_plugins(pin):
        for program in plugin.get("reservedPrograms", []):
            if (given.get("claims") or {}).get(program) != plugin["name"]:
                fail(f"the recorded program registry lost the pin's reservation of {program} for {plugin['name']}")
    if given != expected:
        fail("the recorded program registry doesn't match the pin's reservations and legacy installs")
    print("program registry: matches the pin")


def linux_cli(pin, app_version, out, origin=None):
    if not VERSION.match(app_version):
        fail(f"bad app version: {app_version}")
    plugin = plugin_of(pin, "cli")
    out = Path(out)
    with tempfile.TemporaryDirectory() as scratch:
        fetched = fetch(plugin, STANDALONE, Path(scratch) / "pinned.tar.gz", origin)
        old, new = f"ardia-cli-{plugin['version']}", f"ardia-cli-{app_version}"
        renamed = lambda name: new + name[len(old):] if name == old or name.startswith(old + "/") else fail(f"{name!r} isn't inside {old}/")
        with tarfile.open(fetched, "r:gz") as source, tarfile.open(out, "w:gz") as target:
            for member in source.getmembers():
                if member.name.startswith("/") or ".." in member.name.split("/"):
                    fail(f"{member.name!r} has an absolute or .. path")
                if not (member.isfile() or member.isdir() or member.issym() or member.islnk()):
                    fail(f"{member.name} is a special file")
                if member.issym() and (member.linkname.startswith("/") or os.path.normpath(os.path.join(os.path.dirname(member.name), member.linkname)).split("/")[0] != old):
                    fail(f"{member.name} links outside {old}/")
                body = source.extractfile(member) if member.isfile() else None
                member.name = renamed(member.name)
                if member.islnk():
                    member.linkname = renamed(member.linkname)
                target.addfile(member, body)
    Path(f"{out}.sha256").write_text(f"{sha256_of(out)}  {out.name}\n", encoding="ascii")
    print(f"{out}: cli {plugin['version']}, verified, as ardia-cli-{app_version}")


def check(pin, label="marketplace-catalog"):
    for plugin in pin["plugins"]:
        installer = plugin["artifacts"].get("installer")
        if installer and installer.get("sha256") and sha256_of(INSTALLER) != installer["sha256"]:
            fail(f"{INSTALLER.relative_to(ROOT)} isn't {plugin['name']} {plugin['version']}'s install.sh: copy it from that release")
    print(f"{label}: {len(pin['plugins'])} pinned, {len(pin.get('comingSoon', []))} coming soon")


def write_pin(name, version, origin=None, path=None):
    path = Path(path) if path else BOOTSTRAP
    document = read_json(path)
    pin = unwrap(document)
    problems = problems_of(pin)
    if problems:
        fail(f"{path}: " + "; ".join(problems))
    plugin = plugin_of(pin, name)
    plugin["version"] = version
    if plugin.get("release"):
        plugin["release"] = re.sub(r"/[^/]+$", f"/{name}-v{version}", plugin["release"])
    for key, artifact in plugin["artifacts"].items():
        artifact["file"] = re.sub(r"\d+\.\d+\.\d+(-[a-z]+\.\d+)?", version, artifact["file"], count=1) if key != "installer" else artifact["file"]
        artifact.pop("url", None)
        with tempfile.TemporaryDirectory() as scratch:
            source = artifact_source(plugin, artifact, origin)
            local = Path(scratch) / artifact["file"]
            download(source, local)
            artifact["sha256"] = sha256_of(local)
    path.write_text(json.dumps(document, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"pinned {name} {version}")


def bootstrap_drift(network, bootstrap):
    pinned = {plugin["name"]: plugin for plugin in bootstrap.get("plugins", [])}
    drift = []
    for plugin in network.get("plugins", []):
        name = plugin["name"]
        compiled = pinned.get(name)
        if compiled is None:
            drift.append(f"{name} {plugin['version']} isn't in the bootstrap pin")
            continue
        if plugin["version"] != compiled["version"]:
            drift.append(f"{name} is {plugin['version']} in the catalog but {compiled['version']} in the bootstrap pin")
            continue
        for key, artifact in sorted(plugin.get("artifacts", {}).items()):
            compiled_sha = (compiled.get("artifacts", {}).get(key) or {}).get("sha256")
            if artifact.get("sha256") != compiled_sha:
                drift.append(f"{name} {plugin['version']} {key} is {artifact.get('sha256')} in the catalog but {compiled_sha} in the bootstrap pin")
    return drift


def freeze(pin, out):
    out = Path(out)
    partial = out.with_name(out.name + ".partial")
    partial.write_text(json.dumps(pin, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    os.replace(partial, out)
    print(f"{out}: {len(pin['plugins'])} pinned, frozen for this release")


def main():
    parser = argparse.ArgumentParser(description=DESCRIPTION, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--pin", default=None, help="explicit pin JSON file (default: the bootstrap pin; overrides --marketplace-url)")
    parser.add_argument("--marketplace-url", default=os.environ.get(MARKETPLACE_URL_ENV) or None, help=f"marketplace official catalog URL (e.g. {DEFAULT_MARKETPLACE_URL})")
    parser.add_argument("--history", default=str(HISTORY), help="the release history (default: apps/browser/official-plugins-history.json)")
    parser.add_argument("--from", dest="origin", help="read artifacts from this folder instead of the release")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check")
    commands.add_parser("describe")
    published = commands.add_parser("published")
    published.add_argument("name")
    published.add_argument("artifact", choices=sorted(ARTIFACTS))
    one = commands.add_parser("fetch")
    one.add_argument("name")
    one.add_argument("artifact", choices=sorted(ARTIFACTS))
    one.add_argument("out")
    every = commands.add_parser("fixtures")
    every.add_argument("out")
    commands.add_parser("signed-pin")
    commands.add_parser("history-check")
    commands.add_parser("registry")
    verifying = commands.add_parser("verify-registry")
    verifying.add_argument("recorded")
    linux = commands.add_parser("linux-cli")
    linux.add_argument("app_version")
    linux.add_argument("out")
    freezing = commands.add_parser("freeze")
    freezing.add_argument("out")
    checking = commands.add_parser("verify-signature")
    checking.add_argument("payload")
    checking.add_argument("signature")
    checking.add_argument("keys")
    pinning = commands.add_parser("pin")
    pinning.add_argument("name")
    pinning.add_argument("version")
    args = parser.parse_args()
    if args.command == "pin":
        if not VERSION.match(args.version):
            fail(f"bad version: {args.version}")
        return write_pin(args.name, args.version, args.origin, args.pin)
    if args.command == "verify-signature":
        payload = Path(args.payload).read_bytes()
        signature = Path(args.signature).read_text(encoding="ascii").strip()
        verified = verify_signed(payload, signature, official_keys(args.keys))
        return print(f"verified {verified['tier']} catalog seq {verified['seq']} signed by {verified['keyId']}")
    pin = load(args.pin, args.marketplace_url)
    if args.command == "freeze":
        if args.marketplace_url and not args.pin:
            drift = bootstrap_drift(pin, load())
            if drift:
                fail("the network catalog doesn't match the bootstrap pin the app compiles in, so it isn't frozen: "
                     + "; ".join(drift)
                     + ". Run official-plugins.py pin <name> <version> to move the bootstrap first")
        return freeze(pin, args.out)
    if args.command == "check":
        return check(pin, args.pin or args.marketplace_url or "official-bootstrap")
    if args.command == "published":
        artifact = plugin_of(pin, args.name)["artifacts"].get(args.artifact) or {}
        sys.exit(0 if artifact.get("sha256") else 1)
    if args.command == "describe":
        for plugin in pin["plugins"]:
            print(f"plugin {plugin['name']} {plugin['version']} {(plugin['artifacts'].get('macos-arm64') or {}).get('sha256')}")
        return
    if args.command == "fetch":
        fetch(plugin_of(pin, args.name), args.artifact, args.out, args.origin)
        return print(f"{args.out}: verified")
    if args.command == "verify-registry":
        return verify_registry(pin, args.recorded)
    if args.command == "registry":
        return print(json.dumps(registry(pin), separators=(",", ":")))
    if args.command == "signed-pin":
        return print(json.dumps(signed_pin(pin, load_history(args.history)), separators=(",", ":"), ensure_ascii=False))
    if args.command == "history-check":
        return history_check(pin, load_history(args.history))
    if args.command == "linux-cli":
        return linux_cli(pin, args.app_version, args.out, args.origin)
    fixtures(pin, args.out, args.origin)


if __name__ == "__main__":
    main()
