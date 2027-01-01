import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
try:
    import tomllib
except ImportError:
    tomllib = None

SERVICE_MACROS = (
    "AC_ENGINE_CALL(",
    "AC_PROFILE_CALL(",
    "AC_ARGS_CALL(",
)
SERVICE_SOURCES = (
    "engine/chromium/src/chrome/browser/ardia",
    "engine/core/src/ardia/core",
)
SERVICE_EXTENSIONS = (".cc", ".mm")
SERVICE_IDENTITY_PREFIX = "engine-services-"
SERVICE_DIR_PREFIX = "engine-services-dir:v1:"
SERVICE_FILE_PREFIX = "engine-services-file:v1:"
SERVICE_NAME_RE = re.compile(r"[A-Za-z0-9_]*")
ENGINE_PACKAGE_DIR = "crates/engine"


def git(*args):
    return subprocess.check_output(["git", *args])


def tracked_entries(commit):
    if git("rev-parse", "HEAD").decode().strip() != commit:
        raise ValueError("the checkout does not match the requested commit")
    git("diff", "--quiet", "HEAD", "--")
    for entry in git("ls-tree", "-r", "-t", "-z", "HEAD").split(b"\0"):
        if not entry:
            continue
        metadata, path = entry.split(b"\t", 1)
        if not metadata.startswith(b"160000 "):
            yield os.fsdecode(path), metadata.decode()


def package_dirs(metadata, root):
    root = Path(root).resolve()
    dirs = {}
    for package in metadata.get("packages", []):
        dirs[package["name"]] = Path(package["manifest_path"]).resolve().parent
        for dependency in package.get("dependencies", []):
            if dependency.get("path"):
                dirs.setdefault(dependency["name"], Path(dependency["path"]).resolve())
    return {name: path.relative_to(root).as_posix() if path.is_relative_to(root) else None for name, path in dirs.items()}


def built_closure(metadata, crates):
    by_name = {package["name"]: package for package in metadata.get("packages", [])}
    unknown = [name for name in crates if name not in by_name]
    if unknown:
        raise ValueError(f"no workspace package named {', '.join(unknown)}")
    seen = set()
    pending = list(crates)
    while pending:
        name = pending.pop()
        if name in seen:
            continue
        seen.add(name)
        for dependency in by_name.get(name, {}).get("dependencies", []):
            if dependency.get("path"):
                pending.append(dependency["name"])
    return seen


def skipped_package_dirs(metadata, root, crates):
    built = built_closure(metadata, crates)
    return sorted(path for name, path in package_dirs(metadata, root).items() if path and name not in built)


def recordable(path, skipped):
    return not any(path == folder or path.startswith(folder + "/") for folder in skipped)


def parse_workspace_metadata(root=None):
    if tomllib is None:
        return None
    root = Path(root or Path.cwd()).resolve()
    manifest = root / "Cargo.toml"
    if not manifest.is_file():
        return None
    try:
        root_data = tomllib.loads(manifest.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    workspace = root_data.get("workspace")
    if not isinstance(workspace, dict):
        return None
    excluded = {
        match.resolve()
        for pattern in workspace.get("exclude", ())
        for match in (root.glob(pattern) if any(ch in pattern for ch in "*?[") else [root / pattern])
    }
    ws_deps = {}
    for dep_key, spec in workspace.get("dependencies", {}).items():
        if isinstance(spec, dict) and spec.get("path"):
            dep_path = (root / spec["path"]).resolve()
            ws_deps[dep_key] = (spec.get("package") or dep_key, str(dep_path))
    member_dirs = []
    seen_dirs = set()
    for pattern in workspace.get("members", ()):
        has_glob = any(ch in pattern for ch in "*?[")
        matches_list = sorted(root.glob(pattern)) if has_glob else [root / pattern]
        for member_dir in matches_list:
            member_dir = member_dir.resolve()
            if member_dir in excluded or member_dir in seen_dirs:
                continue
            member_manifest = member_dir / "Cargo.toml"
            if not member_manifest.is_file():
                if not has_glob:
                    return None
                continue
            seen_dirs.add(member_dir)
            member_dirs.append(member_dir)
    if not member_dirs:
        return None
    packages = []
    for member_dir in member_dirs:
        member_manifest = member_dir / "Cargo.toml"
        try:
            data = tomllib.loads(member_manifest.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return None
        pkg = data.get("package")
        if not isinstance(pkg, dict) or "name" not in pkg:
            continue
        tables = [
            data.get("dependencies", {}),
            data.get("dev-dependencies", {}),
            data.get("build-dependencies", {}),
        ]
        for target_cfg in data.get("target", {}).values():
            if isinstance(target_cfg, dict):
                tables += [
                    target_cfg.get("dependencies", {}),
                    target_cfg.get("dev-dependencies", {}),
                    target_cfg.get("build-dependencies", {}),
                ]
        deps = []
        seen_deps = set()
        for table in tables:
            if not isinstance(table, dict):
                continue
            for dep_key, spec in table.items():
                if not isinstance(spec, dict):
                    continue
                if spec.get("path"):
                    dep_name = spec.get("package") or dep_key
                    dep_path = str((member_dir / spec["path"]).resolve())
                elif spec.get("workspace"):
                    ws_key = spec.get("package") or dep_key
                    if ws_key not in ws_deps:
                        continue
                    dep_name, dep_path = ws_deps[ws_key]
                else:
                    continue
                pair = (dep_name, dep_path)
                if pair not in seen_deps:
                    seen_deps.add(pair)
                    deps.append({"name": dep_name, "path": dep_path})
        packages.append({
            "name": pkg["name"],
            "manifest_path": str(member_manifest),
            "dependencies": deps,
        })
    return {"packages": packages} if packages else None


def workspace_metadata():
    parsed = parse_workspace_metadata()
    if parsed is not None:
        return parsed
    return json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"]))


def agreed_times(receipts):
    if not receipts:
        return {}
    if len(receipts) == 1:
        return receipts[0]
    agreed = {}
    for path, first in receipts[0].items():
        entries = [receipt.get(path) for receipt in receipts]
        if all(entry and entry[0] == first[0] for entry in entries):
            agreed[path] = [first[0], max(entry[1] for entry in entries)]
    return agreed


def holds_artifacts(target_dir):
    return target_dir.is_dir() and any(target_dir.iterdir())


def registered_services(text):
    services = set()
    for raw in text.split("\n"):
        line = raw[:-1] if raw.endswith("\r") else raw
        for macro in SERVICE_MACROS:
            if line.startswith(macro):
                name = SERVICE_NAME_RE.match(line[len(macro):].lstrip()).group(0)
                if name.startswith("ac_"):
                    services.add(name)
                break
    return sorted(services)


def service_digest(prefix, services):
    return prefix + hashlib.sha256("\n".join(services).encode("utf-8")).hexdigest()


def collect_service_identities():
    identities = {}
    for source in SERVICE_SOURCES:
        source_path = Path(source)
        if source_path.is_symlink() or not source_path.is_dir():
            continue
        per_dir = {}
        per_file = {}

        def scan_dir(directory):
            try:
                with os.scandir(directory) as scanner:
                    entries = list(scanner)
            except OSError:
                return None
            services = set()
            for entry in entries:
                if entry.is_symlink():
                    return None
                entry_path = Path(entry.path)
                if entry.is_dir(follow_symlinks=False):
                    child_services = scan_dir(entry_path)
                    if child_services is None:
                        return None
                    services.update(child_services)
                elif entry.is_file(follow_symlinks=False) and os.path.splitext(entry.name)[1] in SERVICE_EXTENSIONS:
                    try:
                        file_services = registered_services(entry_path.read_bytes().decode("utf-8"))
                    except (OSError, UnicodeDecodeError):
                        file_services = []
                    per_file[entry_path.as_posix()] = service_digest(SERVICE_FILE_PREFIX, file_services)
                    services.update(file_services)
            ordered = sorted(services)
            per_dir[directory.as_posix()] = service_digest(SERVICE_DIR_PREFIX, ordered)
            return ordered

        if scan_dir(source_path) is not None:
            identities.update(per_dir)
            identities.update(per_file)
    return identities


def effective_identity(path, metadata, service_identities):
    candidate = service_identities.get(path)
    if candidate is None:
        return metadata
    if candidate.startswith(SERVICE_DIR_PREFIX) and metadata.startswith("040000 "):
        return candidate
    if candidate.startswith(SERVICE_FILE_PREFIX) and metadata.startswith(("100644 ", "100755 ")):
        return candidate
    return metadata


def restore_times(commit, cached):
    needs_services = any(
        isinstance(entry, list) and entry and isinstance(entry[0], str) and entry[0].startswith(SERVICE_IDENTITY_PREFIX)
        for entry in cached.values()
    )
    service_identities = collect_service_identities() if needs_services else {}
    supports_symlinks = os.utime in os.supports_follow_symlinks
    count = 0
    missing_dir = None
    for path, identity in tracked_entries(commit):
        if missing_dir is not None:
            if path.startswith(missing_dir):
                continue
            missing_dir = None
        previous = cached.get(path)
        if not previous:
            continue
        expected = (
            effective_identity(path, identity, service_identities)
            if isinstance(previous[0], str) and previous[0].startswith(SERVICE_IDENTITY_PREFIX)
            else identity
        )
        if previous[0] != expected:
            continue
        try:
            current = os.lstat(path)
        except (FileNotFoundError, NotADirectoryError):
            if identity.startswith("040000 "):
                missing_dir = path + "/"
            continue
        if not supports_symlinks and stat.S_ISLNK(current.st_mode):
            continue
        count += 1
        if current.st_mtime_ns == previous[1]:
            continue
        timestamps = (previous[1], previous[1])
        if supports_symlinks:
            os.utime(path, ns=timestamps, follow_symlinks=False)
        else:
            os.utime(path, ns=timestamps)
    return count


def record_entries(commit, skipped=()):
    if ENGINE_PACKAGE_DIR in skipped:
        effective_skipped = tuple(skipped) + SERVICE_SOURCES
        service_identities = {}
    else:
        effective_skipped = skipped
        service_identities = collect_service_identities()
    recorded = {}
    missing_dir = None
    for path, identity in tracked_entries(commit):
        if missing_dir is not None:
            if path.startswith(missing_dir):
                continue
            missing_dir = None
        if effective_skipped and not recordable(path, effective_skipped):
            continue
        try:
            recorded[path] = [effective_identity(path, identity, service_identities), os.lstat(path).st_mtime_ns]
        except (FileNotFoundError, NotADirectoryError):
            if identity.startswith("040000 "):
                missing_dir = path + "/"
            continue
    return recorded


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=("restore", "record"))
    parser.add_argument("commit")
    parser.add_argument("receipt", type=Path, nargs="+")
    parser.add_argument("--crates", default="")
    args = parser.parse_args()
    if args.command == "restore":
        present = [receipt for receipt in args.receipt if receipt.is_file()]
        stale = [receipt for receipt in args.receipt if not receipt.is_file() and holds_artifacts(receipt.parent)]
        if present and not stale:
            agreed = agreed_times([json.loads(receipt.read_text()) for receipt in present])
            count = restore_times(args.commit, agreed)
            empty = [str(receipt.parent) for receipt in args.receipt if receipt not in present]
            beside = f"; {', '.join(empty)} holds no artifacts, so it builds from scratch" if empty else ""
            print(f"Restored timestamps for {count} unchanged paths{beside}")
        else:
            missing = ", ".join(str(receipt) for receipt in args.receipt if not receipt.is_file())
            print(f"Restored no timestamps: no receipt at {missing}")
    else:
        if len(args.receipt) != 1:
            parser.error("record takes one receipt")
        args.receipt = args.receipt[0]
        crates = [name for name in args.crates.split(",") if name]
        skipped = skipped_package_dirs(workspace_metadata(), Path.cwd(), crates) if crates else []
        recorded = record_entries(args.commit, skipped)
        if skipped:
            print(f"Recorded no timestamps for packages this build skipped: {', '.join(skipped)}")
        args.receipt.write_text(json.dumps(recorded, separators=(",", ":")))


if __name__ == "__main__":
    main()
