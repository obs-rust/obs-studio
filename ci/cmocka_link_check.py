#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.14"
# ///
"""Link the configured Tier 2 Rust fixtures and hybrid libobs on Linux.

No target program is executed. Reuses cmake/cross's soldr SDK/dependency setup
and the unchanged test/cmocka graph, including its deferred link support.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
import tempfile
from pathlib import Path

import ccache_store
import local_gate
import macos_test_artifact
import tier2_front_cache

ROOT = Path(__file__).resolve().parent.parent
TRIPLES = {
    "win-x64": "x86_64-pc-windows-msvc",
    "mac-arm64": "aarch64-apple-darwin",
    "mac-x64": "x86_64-apple-darwin",
}
MAC_ARCHES = {"mac-arm64": "arm64", "mac-x64": "x86_64"}


def configured_targets(reply: Path) -> list[dict]:
    indexes = sorted(reply.glob("index-*.json"))
    if not indexes:
        raise FileNotFoundError(f"No CMake file-api reply in {reply}")
    index = json.loads(indexes[-1].read_text())
    model = json.loads((reply / index["reply"]["codemodel-v2"]["jsonFile"]).read_text())
    return [json.loads((reply / target["jsonFile"]).read_text())
            for target in model["configurations"][0]["targets"]]


def links_rust_archive(target: dict) -> bool:
    # Imported Corrosion archives do not have codemodel target entries.
    return any(Path(part["fragment"].strip('"')).name in ("libobs_rust.lib", "liblibobs_rust.a")
               for part in target.get("link", {}).get("commandFragments", []))

# The cross Tier 2 registry exercises the shipped hybrid owners (#7781). Each
# test's CMake codemodel link fragments must carry the Rust staticlib Corrosion
# imports for the target triple, not the C reference archive.
HYBRID_OWNER_TESTS = {
    "test_happy_eyeballs": "obs_happy_eyeballs_plugin",
    "test_dynamics_threshold": "obs_filters_plugin",
    "test_media_alpha_network": "obs_media_playback_plugin",
    "test_flv_mux": "obs_outputs_plugin",
}
HYBRID_OWNER_FORBIDDEN = {
    "test_happy_eyeballs": ("happy-eyeballs-c-reference",),
    "test_dynamics_threshold": ("obs-filters-dsp-c-reference",),
    "test_flv_mux": ("obs-outputs-mux-c-reference", "happy-eyeballs-c-reference"),
}
# These explicit C reference tests only exist when OBS_BUILD_C_REFERENCE is on;
# when present they must stay on the C archive rather than the Rust staticlib.
C_REFERENCE_TESTS = {
    "test_happy_eyeballs_c_reference": "happy-eyeballs-c-reference",
    "test_happy_eyeballs_cloexec_c_reference": "happy-eyeballs-c-reference",
    "test_happy_eyeballs_gai_error_c_reference": "happy-eyeballs-c-reference",
}


def archive_name(stem: str, alias: str) -> str:
    """Cargo/CMake static archive file name for a crate or C reference target."""
    return f"{stem}.lib" if alias == "win-x64" else f"lib{stem}.a"


def link_file_names(target: dict) -> set[str]:
    return {
        Path(part["fragment"].strip('"')).name
        for part in target.get("link", {}).get("commandFragments", [])
        if part.get("role") == "libraries" and part["fragment"].strip('"').endswith((".lib", ".a"))
    }


def validate_hybrid_owners(reply: Path, alias: str) -> None:
    """Require the cross-built hybrid owner tests to link the Rust archives (#7781)."""
    by_name = {target["name"]: target for target in configured_targets(reply)}
    for test, crate in HYBRID_OWNER_TESTS.items():
        if test not in by_name:
            raise ValueError(f"{alias}: hybrid owner test {test} missing from the cross codemodel")
        names = link_file_names(by_name[test])
        for forbidden in HYBRID_OWNER_FORBIDDEN.get(test, ()):
            if archive_name(forbidden, alias) in names:
                raise ValueError(f"{test}: C reference {forbidden} linked beside the Rust archive")
        want = archive_name(crate, alias)
        if want not in names:
            raise ValueError(f"{test}: expected Rust archive {want} in link libraries, got {sorted(names)}")
    for test, stem in C_REFERENCE_TESTS.items():
        if test not in by_name:
            continue
        names = link_file_names(by_name[test])
        if archive_name(stem, alias) not in names or archive_name("obs_happy_eyeballs_plugin", alias) in names:
            raise ValueError(f"{test}: C reference test must link {stem}, got {sorted(names)}")
    print(f"Tier 2 {alias}: {len(HYBRID_OWNER_TESTS)} hybrid owner Rust archives verified", flush=True)


def defined_symbols(objdump: str, path: Path) -> set[str]:
    """Defined symbol table entries reported by llvm-objdump for one Mach-O object or archive."""
    output = subprocess.run([objdump, "--macho", "--syms", str(path)], cwd=ROOT,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, check=True).stdout
    symbols = set()
    for line in output.splitlines():
        fields = line.split()
        if (len(fields) >= 4 and re.fullmatch(r"[0-9A-Fa-f]{8,16}", fields[0])
                and not any(field.startswith("*UND*") for field in fields)):
            symbols.add(fields[-1])
    return symbols


def verify_linked_hybrid_symbol(reply: Path, work: Path, alias: str, objdump: str) -> str:
    """Prove the linked test extracted a Rust symbol from its owner archive (#7781).

    Listing a static archive in the link command does not prove the linker used
    any member. Compare defined symbols in the target archive and linked test.
    llvm-objdump reads the symbol tables where soldr's LLVM 21 llvm-nm rejects
    rustc's LLVM 22 Mach-O debug attributes.
    """
    test = "test_happy_eyeballs"
    crate = HYBRID_OWNER_TESTS[test]
    archive_file = archive_name(crate, alias)
    by_name = {target["name"]: target for target in configured_targets(reply)}
    fragments = by_name[test].get("link", {}).get("commandFragments", [])
    matches = [Path(part["fragment"].strip('"')) for part in fragments
               if part.get("role") == "libraries"
               and Path(part["fragment"].strip('"')).name == archive_file]
    if len(matches) != 1:
        raise ValueError(f"{test}: expected one {archive_file} link fragment, got {matches}")
    archive = matches[0] if matches[0].is_absolute() else work / matches[0]
    binary = work / "test" / "cmocka" / test
    for path in (archive, binary):
        if not path.is_file():
            raise FileNotFoundError(path)
    common = sorted(symbol for symbol in defined_symbols(objdump, archive) & defined_symbols(objdump, binary)
                    if "obs_happy_eyeballs" in symbol)
    if not common:
        raise ValueError(f"{test}: linked binary defines no Rust symbol from {archive}")
    symbol = next((candidate for candidate in common if "HappyEyeballs7connect" in candidate), common[0])
    print(f"Tier 2 {alias}: {test} defines Rust symbol {symbol} from {archive}", flush=True)
    return symbol


def validate_msvc_providers(reply: Path) -> None:
    for target in configured_targets(reply):
        if target["type"] != "EXECUTABLE" or not links_rust_archive(target):
            continue
        if any(Path(part["fragment"].strip('"')).name == "obs.lib"
               for part in target.get("link", {}).get("commandFragments", [])):
            raise ValueError(f"{target['name']}: standalone Rust/support must not mix with obs.dll's full import library")


def discover_targets(reply: Path) -> list[str]:
    targets = configured_targets(reply)
    by_id = {t.get("id", t["name"]): t for t in targets}

    def uses_rust(target: dict, visited: frozenset[str] = frozenset()) -> bool:
        name = target["name"]
        if name == "libobs_rust-static":
            return True
        if name in visited or target["type"] in ("SHARED_LIBRARY", "MODULE_LIBRARY"):
            return False
        return any(uses_rust(by_id[dep["id"]], visited | {name})
                   for dep in target.get("dependencies", []) if dep["id"] in by_id)

    rust = sorted(t["name"] for t in targets if t["type"] == "EXECUTABLE"
                  and (t["name"].endswith("_rust") or uses_rust(t) or links_rust_archive(t)))
    if not rust or not any(t["name"] == "libobs-cross-shared" and t["type"] == "SHARED_LIBRARY" for t in targets):
        raise ValueError("Tier 2 cross-link inventory needs Rust executables and hybrid libobs")
    return ["libobs-cross-shared", *rust]


# Mach-O filetypes that CTest loads or executes: MH_EXECUTE, MH_DYLIB, MH_BUNDLE.
LOADABLE_FILETYPES = (2, 6, 8)
# Aggregate every test executable joins (test/cmocka/CMakeLists.txt).
MAC_CLOSURE_TARGETS = ["cmocka-tests", "libobs-cross-reference", "libobs-opengl", "libobs-metal", "mac-capture-bundle",
                       "mac-avcapture-bundle", "mac-avcapture-legacy-bundle"]
# mac-x64 runs on Darling/KVM without Swift/Metal (libobs-metal stays Tier 3 hosted macOS).
MAC_X64_CLOSURE_TARGETS = ["cmocka-tests", "libobs-cross-reference", "libobs-opengl", "mac-capture-bundle",
                           "mac-avcapture-bundle", "mac-avcapture-legacy-bundle"]


def mac_closure_targets(alias: str) -> list[str]:
    if alias == "mac-arm64":
        return list(MAC_CLOSURE_TARGETS)
    if alias == "mac-x64":
        return list(MAC_X64_CLOSURE_TARGETS)
    return []


def is_cmake_compiler_id_probe(relative: Path) -> bool:
    """True for CMake's generated CMakeFiles/<version>/CompilerId<LANG>/ probe outputs only."""
    parts = relative.parts[:-1]
    return any(
        parts[index] == "CMakeFiles" and parts[index + 2].startswith("CompilerId")
        for index in range(len(parts) - 2)
    )


def verify_signed_images(work: Path, arch: str = "arm64") -> int:
    """Check the ad-hoc signature of every linked Mach-O executable and dylib for `arch`."""
    count = 0
    for path in sorted(work.rglob("*")):
        if not path.is_file() or path.is_symlink() or path.stat().st_size < 32:
            continue
        # CMake links its compiler-id probe without CMAKE_EXE_LINKER_FLAGS, so x86_64's
        # -Wl,-adhoc_codesign never reaches it, and CTest never loads it (#7614).
        if is_cmake_compiler_id_probe(path.relative_to(work)):
            continue
        with path.open("rb") as handle:
            header = handle.read(16)
        if header[:4] != b"\xcf\xfa\xed\xfe" or int.from_bytes(header[12:16], "little") not in LOADABLE_FILETYPES:
            continue
        macos_test_artifact.verify_macho(path, LOADABLE_FILETYPES, arch=arch)
        count += 1
    if not count:
        raise ValueError(f"no linked Mach-O image under {work}")
    print(f"Tier 2 mac-{arch}: {count} signed {arch} images verified", flush=True)
    return count


# soldr's LLVM 21 ASan runtime deadlocks in AsanInitFromRtl on macOS 26 (forge-ci/soldr#4291), so the
# cross build keeps UBSan only; native macOS builds and runs the ASan targets.
SANITIZER_RUNTIMES = ("libclang_rt.ubsan_osx_dynamic.dylib",)


def sanitizer_option(alias: str) -> list[str]:
    """Per-target sanitizers: off for Windows and mac-x64 (arm64 compiler-rt only); UBSan only for mac-arm64."""
    if alias != "mac-arm64":
        return ["-DOBS_TEST_SANITIZE_PER_TARGET=OFF"]
    return ["-DOBS_TEST_SANITIZE_PER_TARGET=ON", "-DOBS_TEST_SANITIZE_ADDRESS=OFF"]


def sanitizer_runtimes(directory: Path) -> list[Path]:
    return [directory / name for name in SANITIZER_RUNTIMES]


def soldr_download(command: list[str]) -> str:
    """The output of a soldr command that may download, repeated after a network error.

    soldr makes its own four attempts within about a second, so a brief HTTP 503
    ended the whole job (#7812). Remove this when CI uses a soldr with the fix of
    forge-ci/soldr#5298. Any other failure is final.
    """
    for delay in (10, 30, 60, None):
        try:
            return subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  text=True, check=True).stdout
        except subprocess.CalledProcessError as error:
            # It says why soldr failed (#7812).
            print(error.stderr, end="", file=sys.stderr, flush=True)
            if delay is None or "network error:" not in error.stderr:
                raise
            print(f"download failed; trying again in {delay} s", file=sys.stderr, flush=True)
            time.sleep(delay)
    raise AssertionError("unreachable")


def soldr_tool(target: str, *options: str) -> str:
    """One answer of `soldr cc`, which downloads the target's tools on first use."""
    return soldr_download(["soldr", "cc", "--target", target, *options]).strip()


def fetch_cross_tools(target: str) -> None:
    """LLVM and the target's SDK. Cargo needs them too, but downloads them without the retry."""
    for option in ("--print-ar", "--print-sysroot"):
        soldr_tool(target, option)


def darwin_runtime_flags() -> dict[str, str]:
    """Link flags from soldr's managed Darwin compiler-rt.

    The stock SDK driver has no builtins for @available checks (VideoToolbox
    tests use __isPlatformVersionAtLeast) and no sanitizer runtimes; the
    managed resource directory has libclang_rt.osx.a and the ASan/UBSan dylibs.
    """
    receipt = json.loads(soldr_download(
        ["soldr", "toolchain", "darwin", "--target", TRIPLES["mac-arm64"], "--sdk-version", "26.5", "--json"]))
    directory = Path(receipt["compiler_rt"])
    for name in ("libclang_rt.osx.a", *SANITIZER_RUNTIMES):
        if not (directory / name).is_file():
            raise FileNotFoundError(f"soldr Darwin toolchain is missing {directory / name}")
    link = f"{directory / 'libclang_rt.osx.a'} -resource-dir {receipt['clang_resource_dir']}"
    # Executables and plugin modules need the builtins (@available); the shared libobs
    # already carries the Rust compiler_builtins and would collide.
    return {"CMAKE_EXE_LINKER_FLAGS": link, "CMAKE_MODULE_LINKER_FLAGS": link,
            # libobs-metal is Swift: soldr's swiftc (SDK 26.5) compiles and links it on Linux.
            "OBS_CROSS_SWIFTC": receipt["swiftc"],
            "OBS_CROSS_SWIFT_ARGS": ";".join([*receipt["swift_compile_args"], *receipt["swift_link_args"]])}


REGISTRY_SNAPSHOT = ROOT / "ci" / "macos_tier2_registry.txt"


def check_registry_parity(listing: str, snapshot: Path = REGISTRY_SNAPSHOT) -> None:
    """Every test the native macOS pass runs must be registered in the cross graph.

    The snapshot is master's native Tier 2 (macos-26) CTest name list; new
    tests are added to it when they land, never removed to pass.
    """
    registered = set(re.findall(r"Test +#\d+: (\S+)", listing))
    missing = sorted(set(snapshot.read_text().split()) - registered)
    if missing:
        raise ValueError(f"cross registry misses {len(missing)} native macOS tests: {', '.join(missing)}")


def record_registry(work: Path, env: dict[str, str]) -> None:
    """Record the CTest registry this closure was built for (parity evidence)."""
    names = subprocess.run(["ctest", "--test-dir", str(work), "-N"], env=env, check=True,
                           capture_output=True, text=True).stdout
    (work / "ctest-registry.txt").write_text(names)
    check_registry_parity(names)
    print(names.strip().splitlines()[-1], flush=True)


def windows_toolchain(work: Path, target: str) -> Path:
    """Use soldr's clang-cl driver and the lld-link shim beside it.

    `--driver-mode cl` wires the SDK and compiler-rt builtins
    (clang_rt.builtins-x86_64.lib, soldr 0.9.54+) into both; the raw managed
    clang-cl and lld-link do not, which left `__udivti3` unresolved.
    """
    ar, rc, sdk = (soldr_tool(target, flag) for flag in ("--print-ar", "--print-rc", "--print-sysroot"))
    compiler = Path(soldr_tool(target, "--driver-mode", "cl", "--print-cc"))
    linker = compiler.with_name("lld-link")
    for tool in (compiler, linker):
        if not tool.is_file():
            raise FileNotFoundError(f"soldr cl driver is missing {tool}")
    settings = {"CMAKE_SYSTEM_NAME": "Windows", "CMAKE_SYSTEM_PROCESSOR": "AMD64",
                "CMAKE_TRY_COMPILE_CONFIGURATION": "Release", "CMAKE_MSVC_RUNTIME_LIBRARY": "MultiThreadedDLL",
                "CMAKE_C_COMPILER": str(compiler), "CMAKE_CXX_COMPILER": str(compiler),
                "CMAKE_AR": ar, "CMAKE_LINKER": str(linker), "CMAKE_RC_COMPILER": rc,
                "CMAKE_MT": str(Path(ar).resolve().parent / "llvm-mt"), "CMAKE_TRY_COMPILE_TARGET_TYPE": "STATIC_LIBRARY",
                "CMAKE_FIND_ROOT_PATH": sdk, "CMAKE_FIND_ROOT_PATH_MODE_PROGRAM": "NEVER"}
    path = work / "windows-msvc.cmake"
    path.write_text("".join(f'set({key} [==[{value}]==] CACHE STRING "soldr Tier 2 toolchain" FORCE)\n'
                            for key, value in settings.items()))
    return path


def cache_env(work: Path, tools: Path | None = None, store: ccache_store.Store | None = None,
              namespace: str = "") -> dict[str, str]:
    """Share identical compiles, never link results: in the host's store, or in a fresh cache for this pass."""
    # Keep the launcher command stable for kept Ninja trees; only cached objects
    # and policy are ephemeral. The installer re-verifies its pinned binary.
    binary = tier2_front_cache.install(tools or work)
    config = work / "ccache.conf"
    config.write_text(tier2_front_cache.CCACHE_CONF)
    env = {key: value for key, value in local_gate.soldr_env().items() if not key.startswith("CCACHE_")}
    env.update(CCACHE_CONFIGPATH=str(config), CCACHE_DIR=str(work / "objects"),
               CCACHE_MAXSIZE="512M", CCACHE_COMPILERCHECK="content",
               CCACHE_TEMPDIR=str(work / "tmp"), CCACHE_STATSLOG=str(work / "stats.log"),
               CMAKE_C_COMPILER_LAUNCHER=str(binary), CMAKE_CXX_COMPILER_LAUNCHER=str(binary))
    if store is not None:
        env.update(CCACHE_DIR=str(store.directory), CCACHE_MAXSIZE=ccache_store.MAX_SIZE, CCACHE_NAMESPACE=namespace)
        if store.readonly:
            env["CCACHE_READONLY"] = "true"
    return env


def compiler_driver(alias: str) -> Path:
    """The compiler CMake gets for `alias` (cmake/common/soldr.cmake, windows_toolchain)."""
    mode = ["--driver-mode", "cl"] if alias == "win-x64" else []
    return Path(subprocess.run(["soldr", "cc", "--target", TRIPLES[alias], *mode, "--print-cc"], cwd=ROOT,
                               stdout=subprocess.PIPE, text=True, check=True).stdout.strip())


def permanent_store(alias: str) -> tuple[ccache_store.Store | None, str]:
    """The host's compiler cache and this compiler's part of it, or (None, "")."""
    directory = os.environ.get("OBS_CMOCKA_CCACHE_DIR", "").strip()
    store = ccache_store.find(directory, os.environ)
    if store is None:
        print(f"Tier 2 {alias}: no compiler cache at {directory or 'OBS_CMOCKA_CCACHE_DIR'}; using one for this run only",
              flush=True)
        return None, ""
    try:
        namespace = ccache_store.namespace(compiler_driver(alias))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"::warning::Tier 2 {alias}: cannot identify the compiler, so its objects stay in this run: {error}", flush=True)
        return None, ""
    print(f"Tier 2 {alias}: compiler cache {store.directory} ({'read-only' if store.readonly else 'writable'}, "
          f"at most {ccache_store.MAX_SIZE}, {namespace})", flush=True)
    return store, namespace


# More workers than this gain nothing: the longest single step sets the end.
MAX_JOBS = 16
MEMORY_PER_JOB = 1024 ** 3


def default_jobs() -> int:
    """Ninja workers for this job's CPU and memory limits, not the host's."""
    memory = local_gate.linux_memory_limit_bytes()
    by_memory = max(1, memory // MEMORY_PER_JOB) if memory else MAX_JOBS
    return min(MAX_JOBS, local_gate.cpu_limit(), by_memory)


def step_times(log: Path, since_ns: int) -> list[str]:
    """Compile, Rust and link time of one Ninja run, and its slowest steps, from .ninja_log."""
    steps: dict[tuple[int, int, str], str] = {}
    for line in log.read_text(encoding="utf-8").splitlines():
        fields = line.split("\t")
        # start ms, end ms, start time as ns, output, command hash; a kept tree has older runs too.
        if len(fields) == 5 and int(fields[2]) >= since_ns:
            steps.setdefault((int(fields[0]), int(fields[1]), fields[4]), fields[3])
    kinds: dict[str, list[tuple[int, int]]] = {"compile": [], "Rust": [], "link and generate": []}
    for (start, end, _), name in sorted(steps.items()):
        compiled = name.endswith((".o", ".obj", ".pch"))
        kinds["compile" if compiled else "Rust" if "cargo" in name or "/target/" in name else "link and generate"].append((start, end))
    lines = []
    for kind, spans in kinds.items():
        # Time with at least one such step running; waits for another kind do not count.
        wall = last = 0
        for start, end in spans:
            wall += max(0, end - max(start, last))
            last = max(last, end)
        if spans:
            busy = sum(end - start for start, end in spans)
            lines.append(f"{kind}: {len(spans)} steps in {wall / 1000:.0f} s ({busy / 1000:.0f} s summed)")
    slowest = sorted(steps.items(), key=lambda step: step[0][0] - step[0][1])[:3]
    if slowest:
        lines.append("slowest: " + ", ".join(f"{name} {(key[1] - key[0]) / 1000:.0f} s" for key, name in slowest))
    return lines


SCRIPTING_TARGETS = ("obs-scripting", "obslua", "obspython")
SWIG = "swig==4.2.1"  # as cmake/windows/cross-dependencies.cmake; the output of 4.1 needs more than the stable Python ABI


def host_swig() -> Path:
    """SWIG for this host: obs-deps has it as a Windows program only."""
    package = subprocess.run([
        *f"uv run --no-project --with {SWIG} python -c".split(),
        "import pathlib, swig; print(pathlib.Path(swig.__file__).parent)",
    ], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True).stdout.strip()
    return Path(package) / "data/bin/swig"


def swig_library(swig: Path) -> Path:
    return swig.parents[1] / "share/swig" / SWIG.partition("==")[2]


def scripting_args(alias: str, wine_only: bool) -> list[str]:
    """cmake/cross/tier2.cmake adds obs-scripting when it gets a SWIG (#8026). The Wine run has no use for it."""
    if alias != "win-x64" or wine_only:
        return []
    swig = host_swig()
    return [f"-DSWIG_EXECUTABLE={swig}", f"-DSWIG_DIR={swig_library(swig)}"]


def windows_plugin_targets(reply: Path) -> list[str]:
    """The Windows plugin OBJECT targets the win-x64 cross link must compile, and obs-scripting with its modules.

    `cmake/cross/CMakeLists.txt` defines one OBJECT library per Windows plugin
    unity group; building it compiles the group without linking. The cross
    project only configures Windows targets for win-x64, so every `-cross`
    OBJECT target here is Windows-only.
    """
    try:
        targets = configured_targets(reply)
    except FileNotFoundError:
        # A unit test with no configured tree has no reply to read.
        return []
    return sorted(t["name"] for t in targets
                  if (t["name"].endswith("-cross") and t["type"] == "OBJECT_LIBRARY") or t["name"] in SCRIPTING_TARGETS)


def build_targets(alias: str, work: Path, jobs: int, env: dict[str, str],
                  all_tests: bool = False, include_link_checks: bool = False) -> None:
    reply = work / ".cmake/api/v1/reply"
    targets = discover_targets(reply)
    wine_only = all_tests and not include_link_checks
    if wine_only:
        # Every cmocka executable, for the Wine run (ci/tier2_wine.py).
        targets = ["libobs-cross-shared", "cmocka-tests"]
    if alias == "win-x64":
        # LLD and native LINK resolve late archive members differently. Enforce
        # the component boundary even when LLD happens to accept an import mix.
        validate_msvc_providers(reply)
        if not wine_only:
            objects = windows_plugin_targets(reply)
            if include_link_checks and "libobs-cross" not in objects:
                raise ValueError("combined Windows Tier 2 build requires libobs-cross")
            targets = [*targets, *objects]
            if include_link_checks:
                # Keep standalone fixtures even if cmocka-tests stops depending on them.
                targets = list(dict.fromkeys([*targets, "cmocka-tests"]))
    if alias in MAC_ARCHES:
        targets = [*targets, *mac_closure_targets(alias)]
    (work / "link-targets.json").write_text(json.dumps(targets, indent=2) + "\n")
    print(f"Tier 2 {alias}: linking hybrid libobs and {len(targets) - 1} targets ({jobs} Ninja workers)", flush=True)
    # Only ordinary Wine can defer missing binaries to the runner. CTest
    # cannot detect a failed compile-only target in the combined build.
    started = time.time_ns()
    try:
        subprocess.run(["cmake", "--build", str(work), "--parallel", str(jobs), "--target", *targets,
                        "--", "-k", "0"], cwd=ROOT, env=env, check=not wine_only)
    finally:
        log = work / ".ninja_log"
        if log.is_file():
            for line in step_times(log, started):
                print(f"Tier 2 {alias} {line}", flush=True)
    if alias in MAC_ARCHES:
        verify_signed_images(work, arch=MAC_ARCHES[alias])
        record_registry(work, env)


def link(alias: str, work: Path, jobs: int,
         all_tests: bool = False, include_link_checks: bool = False) -> None:
    store, namespace = permanent_store(alias)
    with tempfile.TemporaryDirectory(prefix="cmocka-link-cache-") as directory:
        env = cache_env(Path(directory), work / "compiler-cache", store, namespace)
        try:
            _link(alias, work, jobs, env, all_tests, include_link_checks)
        finally:
            # This run's calls; --show-stats adds up every job that used the store.
            print(f"Tier 2 {alias} compiler cache, this run:", flush=True)
            subprocess.run([env["CMAKE_C_COMPILER_LAUNCHER"], "--show-log-stats"], env=env, check=False)
            print(f"Tier 2 {alias} compiler cache, in total:", flush=True)
            subprocess.run([env["CMAKE_C_COMPILER_LAUNCHER"], "--show-stats"], env=env, check=False)


def configure_toolchain_args(alias: str, work: Path, target: str) -> list[str]:
    if alias == "win-x64":
        return [f"-DCMAKE_TOOLCHAIN_FILE={windows_toolchain(work, target)}"]
    if alias == "mac-arm64":
        flags = darwin_runtime_flags()
        runtimes = work / "sanitizer-runtimes"
        runtimes.mkdir(exist_ok=True)
        compiler_rt = Path(flags["CMAKE_EXE_LINKER_FLAGS"].split()[0]).parent
        for runtime in sanitizer_runtimes(compiler_rt):
            shutil.copy2(runtime, runtimes / runtime.name)
        return [f"-D{key}={value}" for key, value in flags.items()]
    if alias == "mac-x64":
        # ld64.lld ad-hoc signs arm64 by default, but x86_64 needs -Wl,-adhoc_codesign.
        (work / "sanitizer-runtimes").mkdir(exist_ok=True)
        return [
            "-DCMAKE_EXE_LINKER_FLAGS=-Wl,-adhoc_codesign",
            "-DCMAKE_SHARED_LINKER_FLAGS=-Wl,-adhoc_codesign",
            "-DCMAKE_MODULE_LINKER_FLAGS=-Wl,-adhoc_codesign",
        ]
    return []


def _link(alias: str, work: Path, jobs: int, env: dict[str, str],
          all_tests: bool = False, include_link_checks: bool = False) -> None:
    started = time.monotonic()
    target = TRIPLES[alias]
    local_gate.add_target(target)
    if alias == "mac-arm64":
        # Cargo needs the SDK too, but downloads it without the retry.
        darwin_runtime_flags()
    if alias == "win-x64":
        fetch_cross_tools(target)
    # Invoke Cargo even on a warm tree: the cross project's legacy custom
    # command only depends on manifests, which cannot detect a Rust source edit.
    local_gate.soldr_cargo(["build", "--release", "--locked", "--target", target, "-p", "libobs-rust"])
    print(f"Tier 2 {alias}: Rust archive ready in {time.monotonic() - started:.2f}s", flush=True)
    work.mkdir(parents=True, exist_ok=True)
    wrappers = work / "soldr-tools"
    wrappers.mkdir(exist_ok=True)
    for name in ("cargo", "rustc"):
        wrapper = wrappers / name
        wrapper.write_text(f'#!/bin/sh\nexec soldr {name} "$@"\n')
        wrapper.chmod(0o755)
    toolchain_args = [*configure_toolchain_args(alias, work, target),
                      *scripting_args(alias, all_tests and not include_link_checks)]
    query = work / ".cmake/api/v1/query/codemodel-v2"
    query.parent.mkdir(parents=True, exist_ok=True)
    query.touch()
    archiver = soldr_tool(target, "--print-ar")
    env = dict(env, OBS_CROSS_TARGET=alias, SOLDR_PORCELAIN="0")
    env[f"AR_{target.replace('-', '_')}"] = archiver
    configured = time.monotonic()
    subprocess.run(["cmake", "-S", str(ROOT), "-B", str(work), "-G", "Ninja",
                    f"-DOBS_CROSS_TARGET={alias}", "-DOBS_CROSS_LINK=ON", "-DOBS_CROSS_TIER2=ON",
                    "-DCMAKE_BUILD_TYPE=RelWithDebInfo", f"-DRust_CARGO={wrappers / 'cargo'}",
                    f"-DRust_COMPILER={wrappers / 'rustc'}", f"-DRust_CARGO_TARGET={target}",
                    *sanitizer_option(alias),
                    f"-DCMAKE_C_COMPILER_LAUNCHER={env['CMAKE_C_COMPILER_LAUNCHER']}",
                    f"-DCMAKE_CXX_COMPILER_LAUNCHER={env['CMAKE_CXX_COMPILER_LAUNCHER']}", *toolchain_args], cwd=ROOT, env=env, check=True)
    print(f"Tier 2 {alias}: configured in {time.monotonic() - configured:.2f}s", flush=True)
    validate_hybrid_owners(work / ".cmake/api/v1/reply", alias)
    build_targets(alias, work, jobs, env, all_tests, include_link_checks)
    if alias in MAC_ARCHES:
        verify_linked_hybrid_symbol(work / ".cmake/api/v1/reply", work, alias,
                                    soldr_tool(target, "--print-prog-name=llvm-objdump"))
    print(f"Tier 2 {alias}: linked in {time.monotonic() - started:.2f}s", flush=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--alias", choices=TRIPLES, default="win-x64")
    parser.add_argument("--build", type=Path)
    parser.add_argument("--all-tests", action="store_true", help="build every cmocka executable, not only the Rust fixtures")
    parser.add_argument("--include-link-checks", action="store_true",
                        help="also require the standalone Windows link inventory and a successful build")
    parser.add_argument("--jobs", type=int, default=default_jobs())
    args = parser.parse_args()
    if args.include_link_checks and (not args.all_tests or args.alias != "win-x64"):
        parser.error("--include-link-checks requires --alias win-x64 --all-tests")
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    link(args.alias, (args.build or ROOT / f"build_cmocka_link_{args.alias}").resolve(), args.jobs,
         args.all_tests, args.include_link_checks)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
