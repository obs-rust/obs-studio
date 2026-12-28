#!/usr/bin/env -S uv run --script
"""Collect Linux-linked macOS tests and run them without Cargo (#5008).

Build and execution must use the SAME absolute source and target paths:
CARGO_MANIFEST_DIR and CARGO_BIN_EXE are also compiled into the tests.
Runtime environment relocation cannot rewrite those constants. This helper
fails closed until its caller has established that source-path contract.

    uv run --no-project ci/macos_test_artifact.py build --output build_macos_tests
    uv run --no-project ci/macos_test_artifact.py run --manifest manifest.json
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shlex
import shutil
import struct
import subprocess
import sys
import tomllib
import uuid
from pathlib import Path

import host_platform
from rust_scope import affected

TARGET = "aarch64-apple-darwin"
TARGET_ARCHES = {
    "aarch64-apple-darwin": "arm64",
    "x86_64-apple-darwin": "x86_64",
}
DEFAULT_DARLING_SHARD_SIZE = 500
ROOT = Path(__file__).resolve().parents[1]
TIERS_MANIFEST = ROOT / "ci" / "macos_execution_tiers.toml"


def arch_for_target(target: str) -> str:
    if target not in TARGET_ARCHES:
        raise ValueError(f"unsupported macOS target: {target}")
    return TARGET_ARCHES[target]


def refuse_rosetta(arch: str) -> None:
    """Refuse to run x86_64 tests on Apple silicon.

    Rosetta translates them, and there a float compare sometimes takes the
    wrong branch: a test then reports equal values as different (#7876, #7666).
    """
    if not host_platform.is_macos() or arch != "x86_64":
        return
    # 1 on Apple silicon, also for a translated process; Intel Macs do not have it.
    result = subprocess.run(["sysctl", "-n", "hw.optional.arm64"], capture_output=True, text=True)
    if result.returncode == 0 and result.stdout.strip() == "1":
        raise ValueError("x86_64 tests need an Intel Mac (macos-26-intel): this Mac would translate them with "
                         "Rosetta, which sometimes gets float compares wrong, so no test was run (#7876)")


def build_environment(env: dict[str, str], target: str) -> dict[str, str]:
    """Export target-specific Darwin build/link flags without mutating caller env."""
    arch_for_target(target)
    updated = dict(env)
    if target == "x86_64-apple-darwin":
        # obs-c-oracle uses timespec_get, which requires macOS 10.15+; pin 13.0 to match CMake.
        updated["MACOSX_DEPLOYMENT_TARGET"] = "13.0"
        key = "CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS"
        flag = "-C link-arg=-Wl,-adhoc_codesign"
        existing = updated.get(key, "").strip()
        if flag not in existing:
            updated[key] = f"{existing} {flag}".strip()
    return updated


def within(root: Path, value: str) -> Path:
    path = root / value
    if not path.resolve().is_relative_to(root.resolve()):
        raise ValueError(f"artifact path escapes root: {value}")
    return path


# CPU types of the per-arch macOS apps (#7121): no universal binaries.
CPU_TYPES = {"arm64": 0x100000C, "x86_64": 0x1000007}


def macho_signature(path: Path, data: bytes, allowed_filetypes: tuple[int, ...] = (2,),
                    arch: str = "arm64") -> tuple[bytes, int]:
    magic, cpu, _, kind, commands, size, _, _ = struct.unpack_from("<8I", data)
    if (magic, cpu) != (0xFEEDFACF, CPU_TYPES[arch]) or kind not in allowed_filetypes:
        raise ValueError(f"not an {arch} Mach-O executable: {path}")
    offset = 32
    for _ in range(commands):
        command, length = struct.unpack_from("<2I", data, offset)
        if length < 8 or offset + length > 32 + size:
            raise ValueError(f"invalid Mach-O load command: {path}")
        if command == 0x1D:
            start, count = struct.unpack_from("<2I", data, offset + 8)
            return data[start:start + count], start
        offset += length
    raise ValueError(f"missing {arch} code signature: {path}")


HASHES = {1: hashlib.sha1, 2: hashlib.sha256, 3: lambda data: hashlib.sha256(data)}


def verify_directory(path: Path, directory: bytes, data: bytes, signature_start: int,
                     require_adhoc: bool = True) -> None:
    magic, length, _, flags, hashes, _, _, pages, limit = struct.unpack_from(">9I", directory)
    hash_size, hash_type, _, page_shift = struct.unpack_from("4B", directory, 36)
    if magic != 0xFADE0C02 or (require_adhoc and (not flags & 2 or (hash_size, hash_type) != (32, 2))):
        raise ValueError(f"missing ad-hoc SHA256 CodeDirectory: {path}")
    if hash_type not in HASHES or hash_size > 32:
        raise ValueError(f"unsupported CodeDirectory hash type {hash_type}: {path}")
    if page_shift > 20:
        raise ValueError(f"invalid signed page size: {path}")
    page_size = 1 << page_shift
    if limit != signature_start or not pages or pages != (limit + page_size - 1) // page_size:
        raise ValueError(f"invalid signed page table: {path}")
    if hashes + pages * hash_size > length or length > len(directory):
        raise ValueError(f"truncated signed page table: {path}")
    for page in range(pages):
        digest = HASHES[hash_type](data[page * page_size:min((page + 1) * page_size, limit)]).digest()[:hash_size]
        if directory[hashes + page * hash_size:hashes + (page + 1) * hash_size] != digest:
            raise ValueError(f"invalid code signature page {page}: {path}")


def verify_macho(path: Path, allowed_filetypes: tuple[int, ...] = (2,), arch: str = "arm64",
                 require_adhoc: bool = True) -> None:
    """Verify an arm64 (or, with arch, x86_64) Mach-O and every ad-hoc SHA256 CodeDirectory page.

    require_adhoc=False also accepts the page hashes of a Developer ID
    CodeDirectory (SHA1 or SHA256), for the Xcode-built reference app (#7121).

    ld64.lld signs arm64 by default. Inspect the load command and actual page
    hashes, rather than treating an arbitrary LC_CODE_SIGNATURE as proof.
    Execute-only by default; dependency callers explicitly allow dylibs/bundles.
    """
    data = path.read_bytes()
    signature, signature_start = macho_signature(path, data, allowed_filetypes, arch)
    magic, length, count = struct.unpack_from(">3I", signature)
    # Apple's linker aligns LC_CODE_SIGNATURE with zero padding; ld64.lld
    # normally uses the exact blob size. Padding is outside the signed blob.
    if magic != 0xFADE0CC0 or length > len(signature) or (require_adhoc and any(signature[length:])):
        raise ValueError(f"invalid signature superblob: {path}")
    for index in range(count):
        slot, start = struct.unpack_from(">2I", signature, 12 + index * 8)
        if slot == 0:
            verify_directory(path, signature[start:], data, signature_start, require_adhoc)
            return
    raise ValueError(f"missing CodeDirectory: {path}")


def packages_for(files: list[str] | None, metadata: dict) -> list[str]:
    if files is None:
        return ["--workspace"]
    crates = {
        p["name"]: (str(Path(p["manifest_path"]).parent.relative_to(ROOT)),
                    {d["name"] for d in p["dependencies"]})
        for p in metadata["packages"]
    }
    mode, names = affected(files, crates)
    if mode == "skip":
        return []
    return ["--workspace"] if mode == "workspace" else [argument for name in names for argument in ("-p", name)]


def package_environment(package: dict, target_name: str, cwd: str, manifest: str) -> dict[str, str]:
    env = {"CARGO_MANIFEST_DIR": "{root}/" + cwd,
           "CARGO_MANIFEST_PATH": "{root}/" + manifest,
           "CARGO_PKG_AUTHORS": ":".join(package["authors"]),
           "CARGO_PKG_NAME": package["name"], "CARGO_PKG_VERSION": package["version"],
           "CARGO_CRATE_NAME": target_name.replace("-", "_")}
    version, _, pre = package["version"].partition("-")
    for key, value in zip(("MAJOR", "MINOR", "PATCH"), version.split("."), strict=True):
        env["CARGO_PKG_VERSION_" + key] = value
    env["CARGO_PKG_VERSION_PRE"] = pre
    for field in ("description", "homepage", "repository", "license", "license_file", "readme", "rust_version"):
        env["CARGO_PKG_" + field.upper()] = package.get(field) or ""
    return env


def capture_doctest(binary: Path, args: list[str], root: Path, bundle: Path,
                    cwd: Path, env: dict[str, str], *, target: str = TARGET) -> dict:
    """Stable rustdoc runtool: retain the binary before rustdoc removes it.

    This acknowledges compilation only. The manifest runner must execute the
    retained harness, including its should_panic cases, on macOS. Compile-fail
    and no_run cases are checked by rustdoc on the producer as usual.
    """
    verify_macho(binary, arch=arch_for_target(target))
    identity = uuid.uuid4().hex
    relative = f"target/macos-doctests/{identity}/rust_out"
    destination = within(bundle, relative)
    destination.parent.mkdir(parents=True)
    shutil.copy2(binary, destination)
    cargo_env = {key: value.replace(str(binary), "{root}/" + relative).replace(str(root), "{root}")
                 for key, value in env.items()
                 if key.startswith(("CARGO_PKG_", "CARGO_BIN_EXE_", "RUSTDOC_DOCTEST_"))
                 or key in ("CARGO_MANIFEST_DIR", "CARGO_MANIFEST_PATH", "CARGO_CRATE_NAME", "OUT_DIR")}
    entry = {"package": env["CARGO_PKG_NAME"], "binary": relative,
             "cwd": str(cwd.relative_to(root)), "env": cargo_env, "args": args, "kind": "doctest"}
    records = bundle / "doctest-records"
    records.mkdir(exist_ok=True)
    (records / f"{identity}.json").write_text(json.dumps(entry) + "\n")
    return entry


def doctest_environment(root: Path, bundle: Path, env: dict[str, str], *, target: str = TARGET) -> dict[str, str]:
    # soldr's Cargo target rustflags do not reach rustdoc's test linker. Ask
    # soldr for its SDK-aware driver rather than using a system clang.
    arch_for_target(target)
    linker = subprocess.run(["soldr", "cc", "--target", target, "--print-linker"],
                            cwd=root, env=env, capture_output=True, text=True, check=True).stdout.strip()
    if not linker:
        raise ValueError("soldr did not provide the Darwin linker")
    runtool = ["uv", "run", "--no-project", "--script", str(root / "ci/macos_test_artifact.py"), "capture-doctest"]
    flags = ["-C", f"linker={linker}"]
    if target == "x86_64-apple-darwin":
        flags.extend(["-C", "link-arg=-Wl,-adhoc_codesign"])
    flags.extend(["--test-runtool", runtool[0]])
    for argument in runtool[1:]:
        flags.extend(["--test-runtool-arg", argument])
    updated = build_environment(env, target)
    return updated | {"RUSTDOCFLAGS": shlex.join(flags), "OBS_MACOS_DOCTEST_ROOT": str(root),
                      "OBS_MACOS_DOCTEST_BUNDLE": str(bundle), "OBS_MACOS_DOCTEST_TARGET": target}


def finalize(bundle: Path, manifest: dict) -> None:
    manifest["files"] = {str(path.relative_to(bundle)): hashlib.sha256(path.read_bytes()).hexdigest()
                         for path in sorted(bundle.rglob("*")) if path.is_file() and path != bundle / "manifest.json"}
    manifest["executables"] = [name for name in manifest["files"] if os.access(bundle / name, os.X_OK)]
    (bundle / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


def copy_artifact(root: Path, bundle: Path, path: str) -> str:
    rel = str(Path(path).relative_to(root))
    source = within(root, rel)
    destination = within(bundle, rel)
    destination.parent.mkdir(parents=True, exist_ok=True)
    if source.is_dir():
        # Validate descendants too; copytree follows file/directory symlinks.
        for child in source.rglob("*"):
            within(root, str(child.relative_to(root)))
        shutil.copytree(source, destination, dirs_exist_ok=True)
    else:
        shutil.copy2(source, destination)
    return rel


def collect_build_scripts(events: list[dict], root: Path, bundle: Path, target_directory: Path,
                          *, target: str = TARGET) -> dict:
    scripts = {}
    for event in events:
        if event.get("reason") != "build-script-executed":
            continue
        output = event.get("out_dir")
        if output:
            copy_artifact(root, bundle, output)
        # A build dependency can execute the same package's build script for
        # both hosts. Retain both outputs, but use Darwin's env regardless of
        # Cargo event ordering. Pure host dependencies have no target event.
        if event["package_id"] not in scripts or (output and Path(output).is_relative_to(target_directory / target)):
            scripts[event["package_id"]] = event
    return scripts


def collect(metadata: dict, events: list[dict], root: Path, bundle: Path, args: list[str],
            *, target: str = TARGET) -> dict:
    if not events or events[-1] != {"reason": "build-finished", "success": True}:
        raise ValueError("Cargo did not report a complete successful build")
    arch = arch_for_target(target)
    packages = {p["id"]: p for p in metadata["packages"]}
    scripts = collect_build_scripts(
        events, root, bundle, Path(metadata.get("target_directory", root / "target")), target=target)
    tests = []

    def relative(path: str) -> str:
        return str(Path(path).relative_to(root))

    def portable(value: str) -> str:
        return value.replace(str(root), "{root}")

    for event in events:
        if event.get("reason") != "compiler-artifact" or not event.get("executable"):
            continue
        executable = event["executable"]
        verify_macho(Path(executable), arch=arch)
        binary = copy_artifact(root, bundle, executable)
        if not event["profile"]["test"]:
            continue  # helper executable used by CARGO_BIN_EXE, still transported
        package = packages[event["package_id"]]
        cwd = relative(str(Path(package["manifest_path"]).parent))
        env = package_environment(package, event["target"]["name"], cwd, relative(package["manifest_path"]))
        script = scripts.get(event["package_id"], {})
        env.update({key: portable(value) for key, value in script.get("env", [])})
        if script.get("out_dir"):
            env["OUT_DIR"] = "{root}/" + relative(script["out_dir"])
        tests.append({"package": package["name"], "binary": binary, "cwd": cwd, "env": env, "args": args})
    result = {"version": 1, "target": target, "build_root": str(root), "tests": tests}
    bundle.mkdir(parents=True, exist_ok=True)
    (bundle / "manifest.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def check_test_inventory(metadata: dict, events: list[dict], packages: list[str]) -> bool:
    """Match Cargo's successful result to every selected default test target."""
    selected = set(metadata["workspace_members"]) if packages == ["--workspace"] else {
        package["id"] for package in metadata["packages"] if package["name"] in packages[1::2]}
    expected = {(package["id"], target["name"]) for package in metadata["packages"] if package["id"] in selected
                for target in package["targets"] if target["test"] and "bench" not in target["kind"]}
    actual = {(event["package_id"], event["target"]["name"]) for event in events
              if event.get("reason") == "compiler-artifact" and event["profile"]["test"] and event.get("executable")}
    if actual != expected:
        raise ValueError(f"test target inventory mismatch: missing={sorted(expected - actual)}, extra={sorted(actual - expected)}")
    return bool(expected)


def validate_native_fixtures(root: Path, *, target: str = TARGET) -> None:
    from macos_native_fixtures import TESTS

    arch = arch_for_target(target)
    index = json.loads((root / "native-fixtures/index.json").read_text())
    expected = ["native_build::" + name for name in TESTS]
    if (index.get("version") != 1 or index.get("target") != target
            or index.get("complete") is not True or index.get("tests") != expected or not index.get("signed")):
        raise ValueError("native fixture inventory is incomplete")
    for name in expected:
        manifest = json.loads((root / "native-fixtures" / name.replace("::", "--") / "manifest.json").read_text())
        if (manifest.get("complete") is not True or manifest.get("target") != target
                or "linux" not in manifest.get("host", "") or not manifest.get("events")):
            raise ValueError(f"missing native fixture evidence: {name}")
    for name in index["signed"]:
        path = within(root / "native-fixtures", name)
        if arch == "arm64":
            verify_macho(path, allowed_filetypes=(2, 6, 8))
        else:
            verify_macho(path, allowed_filetypes=(2, 6, 8), arch=arch)


def validate_inventory(data: dict, root: Path, *, target: str = TARGET) -> None:
    if not data.get("doctests_complete"):
        raise ValueError("doctest compilation was not completed")
    for name, digest in data["files"].items():
        path = within(root, name)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"artifact checksum mismatch: {path}")
    for name in data.get("executables", []):
        path = within(root, name)
        if name not in data["files"]:
            raise ValueError(f"executable missing from artifact inventory: {path}")
        path.chmod(path.stat().st_mode | 0o111)
    if data.get("native_fixtures"):
        validate_native_fixtures(root, target=target)


def validate_qt_inventory(data: dict) -> None:
    from macos_qt_artifact import CONTRACTS

    actual = {entry["package"].removeprefix("Qt/") for entry in data["tests"] if entry.get("kind") == "qt-contract"}
    if data.get("qt_contracts_complete") != list(CONTRACTS) or actual != set(CONTRACTS):
        raise ValueError("required Qt contract payload is incomplete")


def entry_env_overrides(entry: dict, root: Path, base: dict[str, str] | None = None) -> dict[str, str]:
    overrides = {key: value.replace("{root}", str(root)) for key, value in entry["env"].items()}
    for key, values in entry.get("env_path_prepend", {}).items():
        paths = [value.replace("{root}", str(root)) for value in values]
        existing = overrides.get(key) or (base.get(key) if base else None)
        if existing:
            paths.append(existing)
        overrides[key] = os.pathsep.join(paths)
    return overrides


def entry_environment(entry: dict, root: Path) -> dict[str, str]:
    env = dict(os.environ)
    env.update(entry_env_overrides(entry, root, base=env))
    return env


def darling_prefix_path(prefix: Path | None = None) -> Path:
    if prefix is not None:
        return prefix
    if os.environ.get("DARLINGPREFIX"):
        return Path(os.environ["DARLINGPREFIX"])
    if os.environ.get("DARLING_HOME"):
        return Path(os.environ["DARLING_HOME"]) / ".darling"
    return Path.home() / ".darling"


def ensure_darling_prefix(root: Path, prefix: Path | None = None) -> Path:
    """Initialize the Darling prefix if needed and map `{root}` -> `/Volumes/SystemRoot{root}`.

    When `darling` is installed, create the workspace symlink from inside Darling's live
    OverlayFS mount rather than mutating the host-side `upperdir` after boot (mutating a
    mounted OverlayFS upperdir triggers stale negative dentries / ESTALE on `/opt`).
    """
    prefix_dir = darling_prefix_path(prefix)
    prefix_dir.parent.mkdir(parents=True, exist_ok=True)
    resolved = root.resolve()
    relative = resolved.relative_to("/")
    target = Path("/Volumes/SystemRoot") / relative
    if shutil.which("darling"):
        script = (
            f"mkdir -p {shlex.quote(str(resolved.parent))} && "
            f"ln -sfn {shlex.quote(str(target))} {shlex.quote(str(resolved))}"
        )
        subprocess.run(["darling", "shell", "sh", "-c", script], env=darling_host_env(prefix_dir), check=True)
        return prefix_dir
    prefix_dir.mkdir(parents=True, exist_ok=True)
    link = prefix_dir / relative
    link.parent.mkdir(parents=True, exist_ok=True)
    if link.is_symlink():
        if Path(os.readlink(link)) == target:
            return prefix_dir
        link.unlink()
    elif link.exists():
        raise ValueError(f"Darling prefix root path already exists and is not a symlink: {link}")
    link.symlink_to(target)
    return prefix_dir


def darling_host_env(prefix: Path) -> dict[str, str]:
    env = dict(os.environ)
    env["DARLINGPREFIX"] = str(prefix)
    env["DPREFIX"] = str(prefix)
    if prefix.parent.is_dir():
        env["HOME"] = str(prefix.parent)
    return env


def darling_shell_command(command: list[str], cwd: Path, env_overrides: dict[str, str]) -> list[str]:
    """Run a Darwin binary inside `darling shell sh -c` with explicit env propagation."""
    parts = [f"cd {shlex.quote(str(cwd))}"]
    if env_overrides:
        assignments = " ".join(f"{key}={shlex.quote(value)}" for key, value in sorted(env_overrides.items()))
        exec_part = f"env {assignments} {shlex.join(command)}"
    else:
        exec_part = shlex.join(command)
    return ["darling", "shell", "sh", "-c", f"{parts[0]} && {exec_part}"]


def parse_libtest_list(output: str) -> list[str]:
    tests = []
    for line in output.splitlines():
        if line.endswith(": test"):
            name = line[:-6].strip()
            if name:
                tests.append(name)
    return tests


def shard_test_names(names: list[str], shard_size: int) -> list[list[str]]:
    """Group libtest names by top-level prefix and bound every shard to <= shard_size."""
    if shard_size < 1:
        raise ValueError("shard_size must be positive")
    if not names:
        return []
    if len(names) <= shard_size:
        return [list(names)]
    groups: dict[str, list[str]] = {}
    for name in names:
        prefix = name.split("::", 1)[0]
        groups.setdefault(prefix, []).append(name)
    shards: list[list[str]] = []
    current: list[str] = []
    for prefix in sorted(groups):
        items = groups[prefix]
        for offset in range(0, len(items), shard_size):
            chunk = items[offset:offset + shard_size]
            if current and len(current) + len(chunk) > shard_size:
                shards.append(current)
                current = []
            current.extend(chunk)
    if current:
        shards.append(current)
    return shards


def list_darling_tests(binary: Path, arguments: list[str], cwd: Path,
                       env_overrides: dict[str, str], host_env: dict[str, str],
                       timeout: float | None) -> list[str] | None:
    cmd = darling_shell_command([str(binary), *arguments, "--list"], cwd, env_overrides)
    result = subprocess.run(cmd, env=host_env, capture_output=True, text=True, timeout=timeout)
    names = parse_libtest_list(result.stdout) if result.returncode == 0 else []
    if names:
        return names
    # Without names the caller fails the run, so say why (20 lines of each stream).
    tails = ["\n".join(stream.splitlines()[-20:]) for stream in (result.stdout, result.stderr) if stream.strip()]
    print(f"darling --list found no tests ({binary}), exit code {result.returncode}:\n"
          + ("\n".join(tails) or "(no output)"), flush=True)
    return None


def normalize_returncode(status: int) -> int:
    return status if status >= 0 else 128 - status


def load_darling_rust_exclusions(tiers_path: Path = TIERS_MANIFEST) -> dict[str, set[str]]:
    """Return {package: {test_name, ...}} explicitly partitioned to Tier 2 KVM or Tier 3 hosted macOS."""
    if not tiers_path.is_file():
        return {}
    data = tomllib.loads(tiers_path.read_text(encoding="utf-8"))
    exclusions: dict[str, set[str]] = {}
    for section in ("tier2_kvm", "tier3_hosted_macos"):
        for item in data.get(section, {}).get("rust", []):
            full = str(item.get("name", "")).strip()
            if "::" not in full:
                continue
            package, test_name = full.split("::", 1)
            exclusions.setdefault(package, set()).add(test_name)
    return exclusions


def probe_entry_tests(binary, arguments, cwd, overrides, host_env, timeout, darling, run):
    if darling:
        return list_darling_tests(binary, arguments, cwd, overrides, host_env, timeout)
    result = run([str(binary), *arguments, "--list"], capture_output=True, text=True)
    return parse_libtest_list(result.stdout) if result.returncode == 0 else None


def run_darling_entry(entry: dict, binary: Path, arguments: list[str], cwd: Path, root: Path,
                      host_env: dict[str, str], *, shard_size: int,
                      excluded_tests: set[str] | None = None, darling: bool = True) -> int:
    overrides = entry_env_overrides(entry, root)
    timeout = entry.get("timeout")
    excluded = excluded_tests or set()
    should_probe = (shard_size > 0 or bool(excluded)) and entry.get("kind") not in ("doctest", "qt-contract")
    def command(args: list[str]) -> list[str]:
        return darling_shell_command(args, cwd, overrides) if darling else args

    def run(args: list[str], **kwargs):
        return subprocess.run(command(args), env=host_env, timeout=timeout,
                              **({} if darling else {"cwd": cwd}), **kwargs)

    names = probe_entry_tests(binary, arguments, cwd, overrides, host_env, timeout, darling, run) if should_probe else None
    if should_probe and not names:
        print(f"Failed to list test inventory: {binary}", flush=True)
        return 1
    if names is not None and excluded:
        before = len(names)
        names = [name for name in names if name not in excluded]
        skipped = before - len(names)
        if skipped:
            print(f"Partitioned {skipped} {entry['package']} test(s) to Tier 2/3 per ci/macos_execution_tiers.toml",
                  flush=True)
        if not names:
            return 0
    if names and (len(names) > shard_size > 0 or excluded):
        effective_shard = shard_size if shard_size > 0 else len(names)
        shards = shard_test_names(names, effective_shard)
        exact = [] if "--exact" in arguments else ["--exact"]
        for index, shard in enumerate(shards, 1):
            print(f"Running {entry['package']} shard {index}/{len(shards)} ({len(shard)} tests): {binary}", flush=True)
            status = run([str(binary), *arguments, *exact, *shard]).returncode
            if status:
                return normalize_returncode(status)
        return 0
    print(f"Running {entry['package']}: {binary}", flush=True)
    status = run([str(binary), *arguments]).returncode
    return normalize_returncode(status)


def resolve_entry(entry: dict, data: dict, root: Path) -> tuple[Path, Path, list[str]]:
    binary = within(root, entry["binary"])
    if entry["binary"] not in data["files"]:
        raise ValueError(f"test missing from artifact inventory: {binary}")
    if not binary.is_file():
        raise FileNotFoundError(binary)
    cwd = within(root, entry["cwd"])
    if not cwd.is_dir():
        raise FileNotFoundError(cwd)
    binary.chmod(binary.stat().st_mode | 0o111)
    arguments = [value.replace("{root}", str(root)) for value in entry["args"]]
    return binary, cwd, arguments


def execute(manifest: Path, root: Path, *, require_qt: bool = False, target: str | None = None,
            darling: bool = False, shard_size: int = DEFAULT_DARLING_SHARD_SIZE,
            darling_prefix: Path | None = None, tiers_path: Path = TIERS_MANIFEST,
            partition: str | None = None) -> int:
    expected_target = target or ("x86_64-apple-darwin" if darling else TARGET)
    arch_for_target(expected_target)
    data = json.loads(manifest.read_text())
    if data["version"] != 1 or data["target"] != expected_target or data["build_root"] != str(root):
        raise ValueError("artifact target/version/source root mismatch (compiled paths cannot be relocated)")
    if not data["tests"] and not (data.get("scope_skipped", False) or data.get("scope_no_tests", False)):
        raise ValueError("empty test manifest without an explicit scope skip")
    if require_qt:
        validate_qt_inventory(data)
    validate_inventory(data, root, target=expected_target)
    host_env = darling_host_env(ensure_darling_prefix(root, darling_prefix)) if darling else None
    selected_partition = partition or ("tier1" if expected_target == "x86_64-apple-darwin" else "full")
    if selected_partition not in ("tier1", "full"):
        raise ValueError(f"unknown test partition: {selected_partition}")
    exclusions = load_darling_rust_exclusions(tiers_path) if selected_partition == "tier1" else {}
    for entry in data["tests"]:
        binary, cwd, arguments = resolve_entry(entry, data, root)
        if darling or exclusions.get(entry["package"]):
            runtime_env = host_env if darling else entry_environment(entry, root)
            assert runtime_env is not None
            status = run_darling_entry(
                entry, binary, arguments, cwd, root, runtime_env, darling=darling,
                shard_size=shard_size, excluded_tests=exclusions.get(entry["package"], set()),
            )
        else:
            env = entry_environment(entry, root)
            print(f"Running {entry['package']}: {binary}", flush=True)
            raw = subprocess.run([str(binary), *arguments], cwd=cwd, env=env, timeout=entry.get("timeout")).returncode
            status = normalize_returncode(raw)
        if status:
            return status
    return 0


def build(output: Path, base: str | None, *, target: str = TARGET) -> int:
    import cmocka_link_check
    import local_gate

    arch_for_target(target)
    if output.exists() and any(output.iterdir()):
        raise ValueError("build output must be empty (stale artifacts cannot prove coverage)")
    env = build_environment(local_gate.soldr_env({"SOLDR_PORCELAIN": "0", "SOLDR_VERDICTS": "off"}), target)
    meta = json.loads(subprocess.run(["soldr", "cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"],
                                     cwd=ROOT, env=env, capture_output=True, text=True, check=True).stdout)
    files = None if base is None else subprocess.run(
        ["git", "diff", "--name-only", base, "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split()
    packages = packages_for(files, meta)
    if not packages:
        output.mkdir(parents=True, exist_ok=True)
        finalize(output, {"version": 1, "target": target, "build_root": str(ROOT),
                          "tests": [], "scope_skipped": True, "doctests_complete": True})
        return 0
    local_gate.add_target(target)
    cmocka_link_check.fetch_cross_tools(target)
    command = ["soldr", "cargo", "test", "--no-run", "--target", target, *packages, "--locked", "--message-format=json"]
    # Do not pipe Cargo through a parser: the producer exit code is authoritative.
    result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
    sys.stderr.write(result.stderr)
    result.check_returncode()
    events = [json.loads(line) for line in result.stdout.splitlines()]
    has_tests = check_test_inventory(meta, events, packages)
    manifest = collect(meta, events, ROOT, output, [], target=target)
    manifest["scope_no_tests"] = not has_tests
    # Stable cross doctests use rustdoc's runtool to capture merged 2024
    # harnesses before temporary cleanup. A standalone should_panic case that
    # cannot be merged fails rustdoc rather than silently losing its assertion.
    result = subprocess.run(["soldr", "cargo", "test", "--doc", "--target", target, *packages, "--locked"],
                            cwd=ROOT, env=doctest_environment(ROOT, output, env, target=target))
    result.check_returncode()
    manifest["tests"].extend(json.loads(path.read_text()) for path in sorted((output / "doctest-records").glob("*.json")))
    manifest["doctests_complete"] = True
    if target == TARGET and any(entry["package"] == "obs-studio-rust" for entry in manifest["tests"]):
        from macos_native_fixtures import prepare

        prepare(ROOT, output, env)
        manifest["native_fixtures"] = True
        for entry in manifest["tests"]:
            if entry["package"] == "obs-studio-rust":
                entry["env"]["OBS_NATIVE_FIXTURES"] = "{root}/native-fixtures"
    finalize(output, manifest)
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    prep = sub.add_parser("prepare-target")
    prep.add_argument("--target", choices=tuple(TARGET_ARCHES), default=TARGET)
    producer = sub.add_parser("build")
    producer.add_argument("--output", type=Path, required=True)
    producer.add_argument("--base")
    producer.add_argument("--target", choices=tuple(TARGET_ARCHES), default=TARGET)
    runner = sub.add_parser("run")
    runner.add_argument("--manifest", type=Path, required=True)
    runner.add_argument("--root", type=Path, default=ROOT)
    runner.add_argument("--require-qt", action="store_true")
    runner.add_argument("--target", choices=tuple(TARGET_ARCHES), default=None)
    runner.add_argument("--partition", choices=("tier1", "full"), default=None,
                        help="Default: Tier 1 for x86_64, full replay for arm64 (nightly).")
    runner.add_argument("--darling", action="store_true")
    runner.add_argument("--darling-prefix", type=Path, default=None)
    runner.add_argument("--shard-size", type=int, default=DEFAULT_DARLING_SHARD_SIZE)
    capture = sub.add_parser("capture-doctest")
    capture.add_argument("binary", type=Path)
    capture.add_argument("args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.command == "prepare-target":
        import local_gate

        local_gate.add_target(args.target)
        return 0
    if args.command == "build":
        return build(args.output.resolve(), args.base, target=args.target)
    if args.command == "capture-doctest":
        capture_doctest(args.binary, args.args, Path(os.environ["OBS_MACOS_DOCTEST_ROOT"]),
                        Path(os.environ["OBS_MACOS_DOCTEST_BUNDLE"]), Path.cwd(), dict(os.environ),
                        target=os.environ.get("OBS_MACOS_DOCTEST_TARGET", TARGET))
        return 0
    refuse_rosetta(arch_for_target(args.target or TARGET))
    return execute(args.manifest, args.root.resolve(), require_qt=args.require_qt, target=args.target,
                   darling=args.darling, shard_size=args.shard_size, darling_prefix=args.darling_prefix,
                   partition=args.partition)


if __name__ == "__main__":
    sys.exit(main())
