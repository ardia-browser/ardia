#!/usr/bin/env python3
"""Downloads one file GitHub's API redirects to storage for, in parallel byte ranges.

  fetch_ranges.py --path /repos/<owner>/<repo>/... --out FILE [--sha256 HEX] [--unzip DIR] [--connections N]
                  [--api URL]

--path is an API path that answers with a redirect: an Actions artifact's .../zip or a release asset. The token in
GH_TOKEN goes to --api only, never to storage. That is GitHub's own API unless you name another; GITHUB_API_URL is
ignored. A range that fails is retried from where it stopped, and an expired link is renewed. When storage can't serve
ranges it downloads the file as one stream. FILE appears only once it is whole, and matches --sha256 when that is given;
an error or an interrupt leaves nothing behind. --unzip unpacks it into DIR, which must be missing or empty and appears
only once everything is in it, and removes FILE.

Exit codes: 0 downloaded, 1 the download failed, 4 the file doesn't match --sha256.
"""

import argparse
import concurrent.futures
import hashlib
import os
import pathlib
import shutil
import signal
import sys
import tempfile
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "ci"))
import artifact_store as store  # noqa: E402

API = "https://api.github.com"
CONNECTIONS = 10
CHUNK = 8 << 20
MISMATCH = 4
store.RATE_LIMIT_BUDGET = store.RATE_LIMIT_CAP = 60.0


class Mismatch(Exception):
    pass


def download(url, part, connections, chunk=CHUNK):
    size = store.blob_size(url)
    with open(part, "w+b") as file:
        if size is None:
            store.download_unranged(url, file)
            return os.fstat(file.fileno()).st_size, 1
        file.truncate(size)
        spans = [(start, min(start + chunk, size) - 1) for start in range(0, size, chunk)]
        pool = concurrent.futures.ThreadPoolExecutor(max_workers=connections)
        try:
            for done in concurrent.futures.as_completed([pool.submit(store.fetch_range, url, file.fileno(), *span) for span in spans]):
                done.result()
        except BaseException:
            pool.shutdown(wait=False, cancel_futures=True)
            raise
        pool.shutdown()
        return size, min(connections, len(spans))


def digest(path):
    found = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(4 << 20), b""):
            found.update(block)
    return found.hexdigest()


def fetch(path, out, sha256=None, unzip=None, connections=CONNECTIONS):
    if unzip and unzip.exists() and any(unzip.iterdir()):
        raise FileExistsError(f"{unzip} isn't empty")
    descriptor, name = tempfile.mkstemp(dir=out.parent, prefix=f".{out.name}.", suffix=".part")
    os.close(descriptor)
    part = pathlib.Path(name)
    began = time.monotonic()
    try:
        size, used = download(store.SignedUrl({"path": path, "name": out.name}), part, connections)
        if sha256 and digest(part) != sha256:
            raise Mismatch(f"{out.name} doesn't match its SHA-256")
        os.replace(part, out)
    finally:
        part.unlink(missing_ok=True)
    print(f"downloaded {size / 1048576:.0f} MB in {time.monotonic() - began:.1f} s ({used} connection{'s' if used > 1 else ''})", file=sys.stderr)
    if unzip:
        folder = pathlib.Path(tempfile.mkdtemp(dir=unzip.parent, prefix=f".{unzip.name}.", suffix=".part"))
        try:
            store.extract(out, {"name": out.name}, folder)
            folder.chmod(0o755)
            folder.rename(unzip)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
            out.unlink()


def interrupted(*_):
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--path", required=True)
    parser.add_argument("--out", required=True, type=pathlib.Path)
    parser.add_argument("--sha256")
    parser.add_argument("--unzip", type=pathlib.Path)
    parser.add_argument("--connections", type=int, default=CONNECTIONS)
    parser.add_argument("--api", default=API)
    options = parser.parse_args()
    store.API = options.api
    signal.signal(signal.SIGTERM, interrupted)
    try:
        fetch(options.path, options.out, options.sha256, options.unzip, options.connections)
        return 0
    except Mismatch as error:
        print(error, file=sys.stderr)
        return MISMATCH
    except KeyboardInterrupt:
        return 130
    except (Exception, SystemExit) as error:
        print(f"{type(error).__name__}: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    sys.stderr.flush()
    os._exit(code)
