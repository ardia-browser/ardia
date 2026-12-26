import os
import sys
from pathlib import Path
from zipfile import ZIP_STORED, ZipFile


def check(system, bundled, abi):
    library = "libcontent_shell_content_view.so"
    with ZipFile(system) as app:
        if any(path.endswith(library) for path in app.namelist()):
            raise ValueError("The default app bundled Chromium")
    with ZipFile(bundled) as app:
        libraries = [path for path in app.namelist() if path.endswith(library)]
        if libraries != [f"lib/{abi}/{library}"]:
            raise ValueError(f"Unexpected Chromium ABIs: {libraries}")
        app.getinfo(f"lib/{abi}/libardia_mobile.so")
        required = [libraries[0], f"lib/{abi}/libtest_trace_processor.so"]
        for path in required:
            if path not in app.namelist():
                raise ValueError(f"Missing Chromium library: {path}")
            with app.open(path) as native:
                if native.read(4) != b"\x7fELF":
                    raise ValueError(f"Invalid native Chromium library: {path}")
        for path in [*required, "assets/content_shell.pak", "assets/icudtl.dat"]:
            entry = app.getinfo(path)
            if not entry.file_size or entry.compress_type != ZIP_STORED:
                raise ValueError(f"Missing or compressed Chromium data: {path}")
    before, after = system.stat().st_size, bundled.stat().st_size
    report = f"Android {abi} debug APK bytes with WebView {before:,}, with Chromium {after:,}, delta {after - before:+,}."
    print(report)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
            print(report, file=summary)


if __name__ == "__main__":
    check(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
