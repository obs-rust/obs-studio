#!/usr/bin/env -S uv run --script
# pyright: basic, reportImplicitRelativeImport=false
"""Which CI jobs a change needs (obs-rust/obs-studio#436).

    uv run ci/ci_scope.py <base-ref> --event <name> --ref <ref>
                                            # writes core/macos/windows to $GITHUB_OUTPUT

One table (LANES) maps path globs to lanes; a lane runs only when a changed
file matches its row, otherwise its job is skipped and passes CI Gate. No
label changes what runs (#992). A master push adds the lanes a PR defers;
schedule, workflow_dispatch, tags and the release gate run everything (#436).
Lanes:
- lint:    always (fmt, clippy, Dylint, formatters, unit tests of the crates
           the diff touches, ci/rust_scope.py): the Fast Gate job;
- tier2:   libobs, the crates linked into libobs (derived from
           rust/libobs-rust/Cargo.toml), test/cmocka, deps, the validate
           tooling, and every plugin/frontend/shared source a cmocka test
           compiles (its ${CMAKE_SOURCE_DIR}/... paths, submodule bumps
           included) -> Tier 2 Linux (cmocka against hybrid libobs and
           libobs-c-reference);
- linux_targets: plugins/<x>/ and shared/<x>/ touched -> the Linux CMake
           targets of those modules (one configure, ENABLE_FRONTEND=OFF, no
           Qt); untouched modules are not built, nothing touched skips the job;
- full:    never from a PR path: every OBS app build (Ubuntu, macOS, Windows,
           Flatpak) runs on schedule, workflow_dispatch, tags and the release gate
           (#436); a master push builds none of them. Platform and Qt files
           are costly: macOS and
           Windows start only for a file of that platform or a shared build
           file (cmake/common, cmake/finders, libobs/cmake, root CMake; NOT
           .github/, whose edits run the ci/ self-tests and the changed jobs
           on master); Qt only for frontend/Qt-linked paths and the Qt job's
           own files. A frontend platform file starts no Windows/macOS Rust
           or Tier 2 job (Windows/macOS Qt lanes are a follow-up), except a
           host-named one (below).
- docs/, ci/, .github/ and unported plugins start nothing but lint.
- docs_only: every changed file is documentation (DOCS_ONLY): a PR or
           merge-queue run skips Fast Gate too, since no Rust, C or CMake
           changed. The Format job's ci/ self-tests, which read AGENTS.md,
           SECURITY.md, the skills and other docs, still run (#2079).
Platform and Qt lanes:
- macos:   macOS code (or shared build/CI config) changed -> macOS Rust
           tests and Tier 2;
- windows: Windows code (or shared build/CI config) changed -> Windows Rust
           tests and Tier 2;
- qt:      frontend/Qt code or a Qt-linked cmocka test changed -> the Linux
           Qt frontend build and its unit tests (#992);
- qt_sdk:  rust/obs-build's Qt SDK resolver changed -> the macOS and
           Windows Rust lanes check it against the published Qt SDKs (#1878);
- core:    libobs or the Rust workspace changed (informational).
Platform is decided by path alone (#897, ci/platform_paths.py): a changed
file of a platform (`win-capture/`, `platform-osx.mm`, `threading-posix.c`,
`rust/*/src/platform/windows/`, `libobs/build/source-sets.d/
LIBOBS_WINDOWS_SOURCES.json` (#3235), ...) starts that platform's jobs. Core files
carry no platform defines (ci/platform_ifdef_ratchet.py). Core PRs select
Windows; merge groups and master pushes select both native Rust lanes, because
the platform builds read it and a Windows-only break in it otherwise lands
unseen (#2916, #2910). `.github/`, `cmake/common/`, `cmake/finders/`, `libobs/cmake/`
(except `os-<os>.cmake` and every other OS-named file there, `rust-os-<os>.cmake`,
`macos/`, `windows/`, `linux/`, which start their own OS (#3237), and a port's hidden-shim
fragment `rust-hidden.d/<crate>-<module>.txt`, plain names Linux checks: #3233),
the root CMake files, crate `build.rs`, `platform/mod.rs` and the C++ cmocka tests (with their
tests.d registrations) stay shared: every platform consumes them, so
`cmake/common/` carries no host branches (#3234,
ci/test_cmake_common_os_neutral.py) and host CMake lives in `cmake/<os>/`.
ci/shared-build-files.txt lists every shared build file; ci/test_shared_build_files.py
fails a new one, so the set only shrinks (#3237).
Host-named files (docs/rust-port/naming.md, #1294) start their OS lane in any
area, Qt areas included: `foo-host-<os>.c.h` (unity group
`foo.host-<os>+.h.c`), a `hosts/<os>/` directory, or a `foo-<os>.pch.<ext>`
precompiled header, <os> in windows|macos|linux|posix (posix -> Linux and
macOS); platform_paths.host_platforms decides it. A Qt-area path still also
starts qt.
Every OBS app build (Ubuntu, macOS, Windows, Flatpak) runs only in the
release gate (`full`). A job that is skipped here can't hide a break: it
runs at the release gate.
"""

from __future__ import annotations

import argparse
import fnmatch
import functools
import json
import os
import re
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from platform_paths import (
    LINUX,
    MACOS,
    WINDOWS,
    host_platforms,
    platforms as name_platforms,
)

CORE_PREFIXES = ("libobs/", "rust/")
CORE_FILES = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml"}
# Build and CI configuration every platform consumes.
SHARED_PREFIXES = ("cmake/common/", "cmake/finders/", "libobs/cmake/")
SHARED_FILES = {"CMakeLists.txt", "CMakePresets.json", "buildspec.json", "plugins/CMakeLists.txt"}
SHARED_PATTERN = re.compile(r"^rust/[^/]+/(?:build\.rs|src/platform/mod\.rs)$")
# libobs/cmake/os-<os>.cmake picks one OS's sources: that OS only (#1051).
# Every other OS-named libobs/cmake file (rust-os-<os>.cmake, macos/,
# windows/, linux/) likewise reaches only its OS (#3237): is_shared defers to
# path_platforms for them.
OS_CMAKE = re.compile(r"^libobs/cmake/os-[a-z]+\.cmake$")
# Trees whose paths carry no OS token, so the name classifier returns None and
# the change matched no lane at all (#scope-completeness). A change to
# libobs-opengl/CMakeLists.txt or a Metal Swift source must start the lane that
# compiles it; silence here is silent under-invalidation, not speed.
TREE_PLATFORMS: dict[str, frozenset[str]] = {
    "libobs-metal/": frozenset({MACOS}),
    "libobs-winrt/": frozenset({WINDOWS}),
    "libobs-d3d11/": frozenset({WINDOWS}),
    "libobs-opengl/": frozenset({LINUX, WINDOWS}),
    "cmake/linux/": frozenset({LINUX}),
    "cmake/macos/": frozenset({MACOS}),
    "cmake/windows/": frozenset({WINDOWS}),
}
# Top-level cmake modules/config every target includes: shared, and they need
# the Linux Tier 2 rebuild too.
CMAKE_SHARED_DIRS = ("cmake/linux/", "cmake/macos/", "cmake/windows/")
# Every platform's Tier 2 compiles these with its own compiler and C++
# library; plain C tests stay Linux-only (#610).
SHARED_TEST = re.compile(r"^test/cmocka/(CMakeLists\.txt|[^/]+\.(cpp|hpp))$")
# A tests.d registration is shared when it registers a C++ test.
TESTS_D = re.compile(r"^test/cmocka/tests\.d/([^/]+)\.cmake$")
# A port's hidden-shim fragment (#3233): plain names only
# (ci/test_hidden_symbol_fragments.py), which Windows never reads and Linux's
# export_list test checks, so it is Linux only. rust-hidden-base.txt and the
# generator stay shared.
HIDDEN_FRAGMENT = re.compile(r"^libobs/cmake/rust-hidden\.d/[^/]+\.txt$")


# Files no build or Rust lint reads (#2079). ci/test_*.py read some of them,
# and the Format job runs those tests on every PR. docs/ci-evidence/ is retired
# (#2686); it stays here so a branch that still carries a snapshot is read as
# documentation rather than product code.
DOCS_ONLY = re.compile(r"^(?:.*\.md|docs/ci-evidence/.*|LICENSE|COPYING|\.gitignore)\Z")


def is_docs(path: str) -> bool:
    return bool(DOCS_ONLY.match(path))


@dataclass(frozen=True)
class Scope:
    core: bool
    macos: bool
    windows: bool
    qt: bool = False
    tier2: bool = False
    full: bool = False
    linux_targets: str = ""
    qt_sdk: bool = False
    docs_only: bool = False
    cross_targets: str = ""
    cross_lint: bool = False
    windows_link: bool = False
    cmocka_link: bool = False


# The Windows Tier 2 Wine lane's own files start the Windows lane, so an edit to
# the lane is proven by the lane itself (#5844).
WINDOWS_TIER2_WINE_FILES = frozenset((
    "ci/tier2_wine.py", "ci/cmocka_link_check.py", "ci/test_tier2_wine.py",
    "ci/install_wine.py", "ci/wine-packages.txt",
))


# The path -> lane table (#992). Adding a module is adding a row. Globs use
# `**` for any depth and `*` within one path segment. Rust crates linked into
# libobs are added to tier2 at run time (linked_crates).
# The Linux Wine lane's own files start the Windows test lane (#5845).
WINE_LANE_FILES = frozenset({"ci/windows_wine_tests.py", "ci/wine-runner.sh"})

LANES: dict[str, tuple[str, ...]] = {
    "cmocka_link": (
        "libobs/**", "rust/libobs-rust/**", "rust/obs-build/**", "test/cmocka/**", "deps/**",
        # win-x64 builds obs-scripting and its Python and Lua modules (#8026).
        "shared/obs-scripting/**", "frontend/api/**",
        "cmake/cross/**", "cmake/common/soldr.cmake", "ci/cmocka_link_check.py",
        "ci/windows_link_check.py", "ci/tier2_front_cache.py", "ci/ccache_store.py", "ci/ci_scope.py", ".github/workflows/build-project.yaml",
        "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "CMakeLists.txt",
    ),
    "tier2": (
        "libobs/**",
        "test/cmocka/**",
        "deps/**",
        "rust/tools/linux-validate/**",
        # The lane's own scripts: only the lane itself proves an edit (#7733).
        "ci/tier2_pack.py",
        "ci/tier2_configure.py",
        "ci/tier2_kept_tree.py",
        "ci/tier2_matrix.py",
        "ci/tier2_front_cache.py",
        "rust/obs-mcp/**",
        "rust/obs-studio-rust/**",
        "rust/obs-sys/**",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
    ),
}


@functools.cache
def _glob(pattern: str) -> re.Pattern[str]:
    out = ""
    i = 0
    while i < len(pattern):
        if pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(out + r"\Z")


def lane_hit(lane: str, path: str, extra: tuple[str, ...] = ()) -> bool:
    return any(_glob(g).match(path) for g in LANES.get(lane, ()) + extra)


# Cmocka tests that build plugin, frontend or shared sources name them as
# ${CMAKE_SOURCE_DIR}/<path>; a change under <path> runs Tier 2 too.
_SOURCE_REF = re.compile(r"\$\{CMAKE_SOURCE_DIR\}/([^\s\"')$;]+)")
CMOCKA_BUILD_FILES = ("test/cmocka/CMakeLists.txt", "test/cmocka/tests.d")
CMOCKA_TEST_GRAPH_DIR = "test/cmocka/build/test-graph.d"
_UNITY_INCLUDE = re.compile(r'^#include\s+"([^"]+)"', re.MULTILINE)
_LINUX_REQUIRES_CONSTANTS: dict[str, bool] = {
    "OS_LINUX": True,
    "OS_WINDOWS": False,
    "OS_MACOS": False,
    "OS_FREEBSD": False,
    "OS_OPENBSD": False,
    "MSVC": False,
}


def _requires_allows_linux(req: object, want: bool = True) -> bool:
    """Whether a test-graph.d `requires` expression can hold on Linux."""
    if req is None:
        return want
    if isinstance(req, bool):
        return req is want
    if isinstance(req, str):
        if req in _LINUX_REQUIRES_CONSTANTS:
            return _LINUX_REQUIRES_CONSTANTS[req] is want
        return True
    if isinstance(req, dict):
        if "not" in req:
            return _requires_allows_linux(req["not"], not want)
        if "all" in req:
            items = req["all"]
            return (
                all(_requires_allows_linux(item, True) for item in items)
                if want
                else any(_requires_allows_linux(item, False) for item in items)
            )
        if "any" in req:
            items = req["any"]
            return (
                any(_requires_allows_linux(item, True) for item in items)
                if want
                else all(_requires_allows_linux(item, False) for item in items)
            )
    return True


def _graph_entry_path(entry: object) -> tuple[str, object]:
    if isinstance(entry, str):
        return entry.rstrip("/"), None
    if isinstance(entry, dict):
        return str(entry.get("path", "")).rstrip("/"), entry.get("requires")
    return "", None


def cmocka_source_paths(texts: list[str]) -> tuple[str, ...]:
    """Source paths (files or directories) the legacy cmocka CMake files compile."""
    found = {m.rstrip("/") for text in texts for m in _SOURCE_REF.findall(text)}
    # A top-level directory (frontend, libobs-opengl) is only an include
    # root; matching it would send every change under it to Tier 2. Drop
    # non-Linux-only paths because regex scanning ignores `if(MSVC)` guards.
    return tuple(
        sorted(
            p
            for p in found
            if "/" in p and ((plat := path_platforms(p)) is None or LINUX in plat)
        )
    )


def _graph_target_paths(
    target: dict, read: Callable[[str], str]
) -> set[str]:
    if target.get("qt") or not _requires_allows_linux(target.get("requires")):
        return set()
    found: set[str] = set()
    for field in ("sources", "watch_inputs"):
        for entry in target.get(field, ()):
            path, entry_req = _graph_entry_path(entry)
            if (
                not path
                or "/" not in path
                or path == "test/cmocka"
                or path.startswith("test/cmocka/")
                or not _requires_allows_linux(entry_req)
            ):
                continue
            found.add(path)
            # Follow unity groups (BUILD.md `foo+.h.c`) compiled by the
            # test target so edits to their included units also run Tier 2.
            if "+." in path:
                found.update(
                    inc.rstrip("/")
                    for inc in _UNITY_INCLUDE.findall(read(path))
                    if "/" in inc and not inc.startswith("test/cmocka/")
                )
    return found


def cmocka_graph_source_paths(
    graphs: list[dict],
    read: Callable[[str], str] = lambda path: "",
) -> tuple[str, ...]:
    """Linux-runnable source and watch_input paths from test-graph.d JSONs."""
    found: set[str] = set()
    for graph in graphs:
        for target in graph.get("targets", {}).values():
            if isinstance(target, dict):
                found.update(_graph_target_paths(target, read))
    return tuple(sorted(found))


def repo_cmocka_source_paths(
    root: Path = Path(__file__).resolve().parent.parent,
) -> tuple[str, ...]:
    files = [
        root / CMOCKA_BUILD_FILES[0],
        *sorted((root / CMOCKA_BUILD_FILES[1]).glob("*.cmake")),
    ]
    paths = set(cmocka_source_paths([read_text(str(f)) for f in files]))
    graph_dir = root / CMOCKA_TEST_GRAPH_DIR
    if graph_dir.is_dir():
        graphs = []
        for graph_file in sorted(graph_dir.glob("*.json")):
            text = read_text(str(graph_file))
            if text:
                graphs.append(json.loads(text))
        paths.update(
            cmocka_graph_source_paths(
                graphs, read=lambda p: read_text(str(root / p))
            )
        )
    return tuple(sorted(paths))


def cmocka_compiles(path: str, refs: tuple[str, ...]) -> bool:
    # path under a referenced source, or a gitlink (submodule root) above one.
    return any(
        path == r or path.startswith(r + "/") or r.startswith(path + "/") for r in refs
    )


# Phase 11 plugin staticlib crates (rust/*-plugin/Cargo.toml) and the Linux
# CMake target(s) that link them. Empty tuple means the staticlib is not built
# on Linux (obs-ipc-util-plugin is Windows-only in shared/ipc-util/CMakeLists.txt).
PLUGIN_STATICLIB_LINUX_TARGETS: dict[str, tuple[str, ...]] = {
    "obs-filters-plugin": ("obs-filters",),
    "obs-happy-eyeballs-plugin": ("obs-outputs",),
    "obs-ipc-util-plugin": (),
    "obs-linux-pipewire-plugin": ("linux-pipewire",),
    "obs-media-playback-plugin": ("obs-ffmpeg",),
    "obs-mux-helper-plugin": ("obs-ffmpeg", "obs-ffmpeg-mux"),
    "obs-nvenc-plugin": ("obs-nvenc",),
    "obs-outputs-plugin": ("obs-outputs",),
}


def linked_crates(read: Callable[[str], str], root: str = "libobs-rust") -> set[str]:
    """Crates libobs links: rust/<root> and its [dependencies] (not dev
    dependencies), transitively, read from the Cargo.toml files."""
    seen: set[str] = set()
    todo = [root]
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        section = ""
        for line in read(f"rust/{name}/Cargo.toml").splitlines():
            line = line.strip()
            if line.startswith("["):
                section = line
            elif section in ("[dependencies]", "[build-dependencies]"):
                m = re.search(r'path\s*=\s*"\.\./([^"/]+)"', line)
                if m:
                    todo.append(m.group(1))
    return seen


def _plugin_staticlib_roots(read: Callable[[str], str]) -> tuple[str, ...]:
    candidates = set(PLUGIN_STATICLIB_LINUX_TARGETS)
    rust_dir = REPO / "rust"
    if rust_dir.is_dir():
        candidates.update(p.parent.name for p in rust_dir.glob("*-plugin/Cargo.toml"))
    return tuple(sorted(name for name in candidates if read(f"rust/{name}/Cargo.toml")))


def plugin_linked_crates(read: Callable[[str], str]) -> set[str]:
    """All rust/*-plugin staticlibs and their transitive non-dev workspace deps."""
    found: set[str] = set()
    for root in _plugin_staticlib_roots(read):
        found |= linked_crates(read, root)
    return found


def plugin_crate_linux_targets(
    read: Callable[[str], str], libobs_crates: set[str]
) -> dict[str, tuple[str, ...]]:
    """Map each plugin staticlib and wrapped core crate to its Linux CMake targets."""
    mapping: dict[str, set[str]] = {}
    for root in _plugin_staticlib_roots(read):
        linux_targets = PLUGIN_STATICLIB_LINUX_TARGETS.get(root, ())
        if not linux_targets:
            continue
        for crate in linked_crates(read, root) - libobs_crates:
            mapping.setdefault(crate, set()).update(linux_targets)
    return {crate: tuple(sorted(ts)) for crate, ts in mapping.items()}


def _plugin_crate_targets_for_path(
    path: str,
    plat: frozenset[str] | None,
    crate_targets: dict[str, tuple[str, ...]],
) -> tuple[str, ...]:
    if not path.startswith("rust/") or (plat is not None and LINUX not in plat):
        return ()
    parts = path.split("/")
    return crate_targets.get(parts[1], ()) if len(parts) >= 2 else ()


def _cmocka_link_hit(
    files: list[str],
    linked: tuple[str, ...],
    plugin_linked: tuple[str, ...],
) -> bool:
    for path in files:
        if lane_hit("cmocka_link", path, linked):
            return True
        if lane_hit("cmocka_link", path, plugin_linked):
            plat = path_platforms(path)
            if plat is None or bool(plat & {WINDOWS, MACOS}):
                return True
    return False


# The OS lanes (#992), transposed: each lists the areas that can start it. A
# changed file starts an OS lane only inside one of its areas, so a
# docs/.../platform-windows.md starts nothing. Core files start Linux only on
# a PR or merge-queue run; a master push adds both platform lanes (#2916).
_ALL_AREAS = (
    "libobs",
    "rust/",
    "frontend/",
    "plugins/",
    "shared/",
    "deps/",
    "cmake/",
    "test/",
    "build-aux/",
)
OS_LANES: dict[str, tuple[str, ...]] = {
    LINUX: _ALL_AREAS,
    WINDOWS: _ALL_AREAS,
    MACOS: _ALL_AREAS,
}

# ONE platform trigger rule, matching the Rust layout: rust/<crate>/src/platform/
# {windows,macos,linux,posix}/..., shared/<x>/platform/..., foo-platform-windows.c.
# posix builds on Linux and macOS. Anything else is core: Linux lane only.
PLATFORM_RULE = re.compile(r"/platform[/-](windows|macos|linux|posix)[/.]")


# libobs/build/modules.d puts each libobs unity group in a lib-module; the
# platform modules build on one OS (#3264). Their group files and the
# precompiled headers those groups include start that OS's lane: by name
# alone libobs.windows+.h.c read as core and started only Linux.
MODULE_PLATFORMS = {
    "platform-linux": frozenset({LINUX}),
    "platform-macos": frozenset({MACOS}),
    "platform-windows": frozenset({WINDOWS}),
    "platform-posix": frozenset({LINUX, MACOS}),
}
GROUP_FILE = re.compile(r"^libobs/build/libobs\.([^+/]+)\+\.h\.(?:c|m)$")
PCH_INCLUDE = re.compile(r'^#include "(libobs/build/[^"]+\.pch\.h)"', re.MULTILINE)
REPO = Path(__file__).resolve().parent.parent


@functools.cache
def module_file_platforms() -> dict[str, frozenset[str]]:
    """libobs/build files that only platform modules' groups use, and their OSes."""
    build = REPO / "libobs" / "build"
    modules_dir = build / "modules.d"
    if not modules_dir.is_dir():
        return {}
    patterns = {
        p.stem: json.loads(p.read_text(encoding="utf-8"))["groups"]
        for p in modules_dir.glob("*.json")
    }
    users: dict[str, set[frozenset[str] | None]] = {}
    for group_file in sorted(build.glob("libobs.*+.h.*")):
        rel = group_file.relative_to(REPO).as_posix()
        m = GROUP_FILE.match(rel)
        if not m:
            continue
        module = next(
            (
                n
                for n, globs in patterns.items()
                if any(fnmatch.fnmatchcase(m.group(1), g) for g in globs)
            ),
            None,
        )
        oses = MODULE_PLATFORMS.get(module or "")
        users.setdefault(rel, set()).add(oses)
        for pch in PCH_INCLUDE.findall(group_file.read_text(encoding="utf-8")):
            users.setdefault(pch, set()).add(oses)
    out = {}
    for path, oses in users.items():
        if None in oses:
            continue  # a core module uses it too: Linux, as before
        out[path] = frozenset().union(*(os for os in oses if os is not None))
    return out


def path_platforms(path: str) -> frozenset[str] | None:
    """The OS lanes a platform file starts, or None for core (Linux only)."""
    if path.startswith("libobs/build/") and path in module_file_platforms():
        return module_file_platforms()[path]
    m = PLATFORM_RULE.search("/" + path)
    if m:
        return {
            "windows": frozenset({WINDOWS}),
            "macos": frozenset({MACOS}),
            "linux": frozenset({LINUX}),
            "posix": frozenset({LINUX, MACOS}),
        }[m.group(1)]
    # Upstream names (win-capture/, mac-*, obs-nix.c, platform-cocoa.m, ...)
    # keep their paths, so this token classifier is permanent: an ambiguous
    # path gets an entry in ci/platform_paths.py, never a rename (#1051).
    return name_platforms(path)


def tree_platforms(path: str) -> frozenset[str] | None:
    for prefix, lanes in TREE_PLATFORMS.items():
        if path.startswith(prefix):
            return lanes
    return None


def is_shared_cmake(path: str) -> bool:
    return path.startswith("cmake/") and not path.startswith(CMAKE_SHARED_DIRS)


def tree_lanes(path: str) -> tuple[bool, bool, bool]:
    """`(macos, windows, tier2)` for trees the name classifier cannot place.

    Kept out of `scope()` so that function stays under the C901 complexity
    budget; `libobs-opengl` is compiled on Linux and Windows, Metal is macOS
    only, and a top-level cmake module is read by every target.
    """
    macos = windows = tier2 = False
    tree = tree_platforms(path)
    if tree is not None:
        macos = MACOS in tree
        windows = WINDOWS in tree
        tier2 = LINUX in tree
    if is_shared_cmake(path):
        return True, True, True
    return macos, windows, tier2


def os_lanes(path: str) -> frozenset[str]:
    if not path.startswith(OS_LANES[LINUX]):
        return frozenset()
    return path_platforms(path) or frozenset({LINUX})


def is_shared(path: str, exists: Callable[[str], bool]) -> bool:
    if OS_CMAKE.match(path):
        return False
    if path.startswith("libobs/cmake/") and path_platforms(path) is not None:
        return False
    if (
        path.startswith(SHARED_PREFIXES)
        or path in SHARED_FILES
        or SHARED_PATTERN.match(path)
        or SHARED_TEST.match(path)
    ):
        return True
    m = TESTS_D.match(path)
    return bool(m) and any(
        exists(f"test/cmocka/{m.group(1)}.{ext}") for ext in ("cpp", "hpp")
    )


# The Linux Qt frontend job (#992) runs only when the change can break the Qt
# frontend build or a Qt-linked unit test; master pushes, schedule and release runs always
# run it (build-project.yaml).
QT_PREFIXES = (
    "frontend/",
    "shared/qt/",
    "shared/properties-view/",
    "plugins/frontend-tools/",
    "plugins/obs-vst3/",
    "rust/obs-vst3/",
    "rust/obs-vst3-native/",
    "rust/obs-vst3-scanner/",
    "rust/obs-vst3-scanner-native/",
    "test/cmocka/vst3-test-",
    "ci/linux_qt_frontend",
    # The C++ lint report runs in the Qt job (#5453).
    "ci/cpp_lint",
    "ci/test_cpp_lint",
)
QT_FILES = {
    "ci/fetch_libs_asset.py",
    "ci/test_qt_fastpath.py",
    "ci/test_qt_cache_budget.py",
    "ci/test_qt_cache_identity.py",
    "test/cmocka/CMakeLists.txt",
    "test/cmocka/test_vst3_host.c",
    "test/cmocka/vst3_scanner_parity.cmake",
    "test/cmocka/tests.d/test_vst3_host.cmake",
    "cmake/finders/FindFFmpeg.cmake",
}
TEST_SOURCE = re.compile(r"^test/cmocka/([^/]+)\.(?:cpp|hpp|c|h)$")


# rust/obs-build's Qt SDK resolver and native Qt test graph: the Windows and
# macOS lanes fetch the published obs-studio-libs SDKs and run them (#1878).
QT_SDK_PATHS = (
    "rust/obs-build/src/qt.rs",
    "rust/obs-build/src/qt/**",
    "rust/obs-build/src/platform/qt_sdk.rs",
    "rust/obs-build/tests/qt_sdk.rs",
    # The native test graph and package linking the Qt tests build through.
    "rust/obs-build/tests/native.rs",
    "rust/obs-build/src/validation.rs",
    "rust/obs-build/src/validation/**",
    "rust/obs-build/src/platform/shared_library.rs",
)


def is_qt_sdk(path: str) -> bool:
    return any(_glob(g).match(path) for g in QT_SDK_PATHS)


def is_qt(path: str, read: Callable[[str], str]) -> bool:
    """Frontend/Qt code, the job's own files, or a Qt-linked cmocka test: a
    tests.d fragment that finds Qt6, or the test source it registers."""
    if path.startswith(QT_PREFIXES) or path in QT_FILES:
        return True
    m = TESTS_D.match(path) or TEST_SOURCE.match(path)
    return bool(m) and "Qt6" in read(f"test/cmocka/tests.d/{m.group(1)}.cmake")


# Areas whose files are Qt/frontend: a platform file there starts no OS Rust
# or Tier 2 job (Windows/macOS Qt lanes are a follow-up).
QT_AREAS = (
    "frontend/",
    "shared/qt/",
    "shared/properties-view/",
    "plugins/frontend-tools/",
    "plugins/obs-vst3/",
)
# Linux CMake targets, one row per module root (#992): the module directory
# is the target name; CI filters to targets that exist and are Linux-built.
LINUX_TARGET_ROOTS = ("plugins/", "shared/")


def linux_target(path: str) -> str | None:
    if not path.startswith(LINUX_TARGET_ROOTS) or path.startswith(QT_AREAS):
        return None
    parts = path.split("/")
    # Gitlink updates name the module directory itself, with no child path.
    # Top-level build files (plugins/CMakeLists.txt etc.) are not targets.
    if len(parts) < 2 or (len(parts) == 2 and "." in parts[1]):
        return None
    plat = path_platforms(path)
    if plat is not None and LINUX not in plat:
        return None  # win-capture/, mac-*/ ... never build on Linux
    return parts[1]


# The cross-compile check (cmake/cross/, #1294) compiles libobs and the
# components its CMakeLists.txt names by `DIR`, for these aliases.
CROSS_LISTS = "cmake/cross/CMakeLists.txt"
CROSS_SELF = ("cmake/cross/", "cmake/common/soldr.cmake", ".github/workflows/build-project.yaml")
CROSS_ALIASES = {WINDOWS: "win-x64", MACOS: "mac-arm64"}
# Windows-only prefixes whose path name does not say Windows; the cross project
# compiles them through their own targets (obs-qsv11's Windows VPL group and
# win-capture's libobs-winrt includes).
CROSS_WINDOWS_DIRS = ("libobs-winrt/", "plugins/obs-qsv11/")


def cross_dirs(read: Callable[[str], str]) -> frozenset[str]:
    """libobs plus every literal `DIR` of the cross CMakeLists."""
    return frozenset({"libobs", *re.findall(r"\bDIR ([\w./-]+)", read(CROSS_LISTS))})


def cross_targets(
    files: list[str],
    read: Callable[[str], str],
    *,
    dirs: frozenset[str] | None = None,
) -> str:
    """The cross aliases a change needs: a Windows or macOS file in a component
    the check compiles, or the check itself (both)."""
    dirs = cross_dirs(read) if dirs is None else dirs
    oses: set[str] = set()
    for path in files:
        if path.startswith(CROSS_SELF):
            oses |= set(CROSS_ALIASES)
        elif path.startswith(CROSS_WINDOWS_DIRS):
            oses.add(WINDOWS)
        elif any(path.startswith(d + "/") for d in dirs):
            oses |= set(host_platforms(path) or path_platforms(path) or ()) & set(
                CROSS_ALIASES
            )
    return ",".join(sorted(CROSS_ALIASES[os] for os in oses))


# Workflow edits on master pushes exercise every master push lane (without
# escalating to release OBS app builds, which stay on tags/release/schedule).
MASTER_WORKFLOW_FULL_SCOPE = frozenset({
    ".github/workflows/build-project.yaml",
    ".github/workflows/push.yaml",
})


def is_master_workflow_edit(files: list[str], event: str, ref: str) -> bool:
    return (
        event == "push"
        and ref == "master"
        and bool(set(files) & MASTER_WORKFLOW_FULL_SCOPE)
    )


def core_native_lanes(core: bool, event: str, ref: str) -> frozenset[str]:
    """Keep PR routing; queue/master core validation runs both native hosts."""
    if core and event == "pull_request":
        return frozenset({WINDOWS})
    if core and (event == "merge_group" or (event == "push" and ref == "master")):
        return frozenset({MACOS, WINDOWS})
    return frozenset()


def native_core_inputs(files: list[str], event: str, core: bool) -> bool:
    """Preserve PR/push routing and keep queue host-only paths narrow."""
    if event != "merge_group":
        return core
    return any(
        (path.startswith(CORE_PREFIXES) or path in CORE_FILES)
        and path_platforms(path) is None and not HIDDEN_FRAGMENT.match(path)
        for path in files
    )


@dataclass(frozen=True)
class ScopeContext:
    """Repo-invariant crate, plugin and cross-compile tables reused across
    repeated `scope()` calls over the same checkout (#8230)."""

    libobs_crates: frozenset[str]
    plugin_crates: frozenset[str]
    linked: tuple[str, ...]
    plugin_linked: tuple[str, ...]
    all_linked: tuple[str, ...]
    crate_targets: dict[str, tuple[str, ...]]
    cross_dirs: frozenset[str]

    @classmethod
    def from_read(cls, read: Callable[[str], str]) -> ScopeContext:
        libobs_crates = frozenset(linked_crates(read))
        plugin_roots = _plugin_staticlib_roots(read)
        plugin_crates: set[str] = set()
        mapping: dict[str, set[str]] = {}
        for root in plugin_roots:
            root_crates = linked_crates(read, root)
            plugin_crates |= root_crates
            linux_targets = PLUGIN_STATICLIB_LINUX_TARGETS.get(root, ())
            if linux_targets:
                for crate in root_crates - libobs_crates:
                    mapping.setdefault(crate, set()).update(linux_targets)
        return cls(
            libobs_crates=libobs_crates,
            plugin_crates=frozenset(plugin_crates),
            linked=tuple(f"rust/{c}/**" for c in sorted(libobs_crates)),
            plugin_linked=tuple(f"rust/{c}/**" for c in sorted(plugin_crates)),
            all_linked=tuple(f"rust/{c}/**" for c in sorted(libobs_crates | plugin_crates)),
            crate_targets={crate: tuple(sorted(ts)) for crate, ts in mapping.items()},
            cross_dirs=cross_dirs(read),
        )


def scope(
    files: list[str],
    exists: Callable[[str], bool] = lambda path: False,
    read: Callable[[str], str] = lambda path: "",
    submodules: frozenset[str] = frozenset(),
    cmocka_paths: tuple[str, ...] = (),
    event: str = "",
    ref: str = "",
    *,
    context: ScopeContext | None = None,
) -> Scope:
    """`exists(path)` says whether a file exists in the checkout, `read(path)`
    returns its text ("" when missing). `submodules` is accepted for callers
    but no path escalates to a full run any more. `event`/`ref` are the
    workflow's, and add native core validation on PRs and master pushes."""
    core = macos = windows = qt = tier2 = qt_sdk = False
    targets: set[str] = set()
    ctx = context or ScopeContext.from_read(read)
    linked = ctx.linked
    plugin_linked = ctx.plugin_linked
    all_linked = ctx.all_linked
    crate_targets = ctx.crate_targets
    for path in files:
        qt |= is_qt(path, read)
        plat = path_platforms(path)
        windows |= path in WINDOWS_TIER2_WINE_FILES
        tree_macos, tree_windows, tree_tier2 = tree_lanes(path)
        macos |= tree_macos
        windows |= tree_windows
        tier2 |= tree_tier2
        # A platform-only file (libobs/**/platform-windows.c) never starts
        # Linux Tier 2 via generic lane globs, unless a Linux-runnable cmocka
        # target in test-graph.d explicitly compiles or watches it.
        if (
            lane_hit("tier2", path, all_linked) and (plat is None or LINUX in plat)
        ) or cmocka_compiles(path, cmocka_paths):
            tier2 = True
        if target := linux_target(path):
            targets.add(target)
        targets.update(_plugin_crate_targets_for_path(path, plat, crate_targets))
        if path.startswith(CORE_PREFIXES) or path in CORE_FILES:
            core = True
        if is_qt_sdk(path):
            qt_sdk = macos = windows = True
        windows |= path in WINE_LANE_FILES
        if HIDDEN_FRAGMENT.match(path):
            continue
        if is_shared(path, exists):
            macos = windows = True
            continue
        if path.startswith(QT_AREAS):
            # A host-named file still starts its OS lane (#1294).
            host = host_platforms(path) or frozenset()
            macos |= MACOS in host
            windows |= WINDOWS in host
            continue
        found = os_lanes(path)
        macos |= MACOS in found
        windows |= WINDOWS in found
    native = core_native_lanes(
        native_core_inputs(files, event, core) or "ci/ci_scope.py" in files, event, ref
    )
    macos |= MACOS in native
    windows |= WINDOWS in native
    workflow_full = is_master_workflow_edit(files, event, ref)
    macos |= workflow_full
    windows |= workflow_full
    qt |= workflow_full
    tier2 |= workflow_full
    docs_only = bool(files) and all(is_docs(path) for path in files)
    if event == "merge_group" and docs_only:
        # Documentation inside a core/frontend tree is still docs-only.
        return Scope(core, False, False, docs_only=True)
    return Scope(
        core,
        macos,
        windows,
        qt,
        tier2,
        False,
        ",".join(sorted(targets)),
        qt_sdk,
        docs_only,
        cross_targets(files, read, dirs=ctx.cross_dirs),
        windows_link=bool(files) and not docs_only,
        cmocka_link=not docs_only and _cmocka_link_hit(files, linked, plugin_linked),
        # Exercise the cross lane when its own implementation/orchestration changes.
        cross_lint=workflow_full or (event == "merge_group" and bool(files) and not docs_only) or bool(set(files) & {
            "ci/local_gate.py", "ci/test_local_gate.py", "ci/ci_scope.py",
            "local-gate.toml", ".github/workflows/build-project.yaml",
        }),
    )


def queue_changed_files() -> list[str]:
    """Diff the entire queue group from its target branch's merge-base.

    A missing/malformed event or unavailable commit must never select less work.
    base_sha can be the preceding queue entry, not the target branch (#4964).
    """
    event_path = os.environ.get("GITHUB_EVENT_PATH")
    if not event_path:
        raise ValueError("GITHUB_EVENT_PATH is missing")
    event = json.loads(Path(event_path).read_text())
    if not isinstance(event, dict):
        raise ValueError("GITHUB_EVENT_PATH JSON must be an object")
    group = event.get("merge_group")
    if not isinstance(group, dict):
        raise ValueError("merge_group must be an object")
    for key in ("base_sha", "head_sha"):
        value = group.get(key)
        if not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{40}", value):
            raise ValueError(f"merge_group.{key} must be a full commit SHA")
    base_ref = group.get("base_ref")
    if not isinstance(base_ref, str) or not base_ref.startswith("refs/heads/"):
        raise ValueError("merge_group.base_ref must be a target branch ref")
    subprocess.run(["git", "check-ref-format", base_ref], check=True, capture_output=True, text=True)
    target = "refs/remotes/origin/" + base_ref.removeprefix("refs/heads/")
    shallow = subprocess.run(
        ["git", "rev-parse", "--is-shallow-repository"],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    # Event Data/CI Gate normally check out full history. Recover it when a
    # caller uses a shallow checkout, and refresh the target rather than relying
    # on a local branch that checkout may not create (or may leave stale).
    subprocess.run(
        ["git", "fetch", "--no-tags", *(["--unshallow"] if shallow == "true" else []),
         "origin", f"+{base_ref}:{target}"],
        check=True, capture_output=True, text=True, timeout=120,
    )
    for key in ("base_sha", "head_sha"):
        subprocess.run(
            ["git", "cat-file", "-e", f"{group[key]}^{{commit}}"],
            check=True, capture_output=True, text=True,
        )
    merge_base = subprocess.run(
        ["git", "merge-base", target, group["head_sha"]],
        check=True, capture_output=True, text=True,
    ).stdout.strip()
    if not re.fullmatch(r"[0-9a-f]{40}", merge_base):
        raise ValueError("merge-group target merge-base must be a full commit SHA")
    return [path for path in subprocess.run(
        ["git", "diff", "--no-ext-diff", "--no-renames", "--name-only", "-z",
         merge_base, group["head_sha"], "--"],
        check=True, capture_output=True, text=True,
    ).stdout.split("\0") if path]


def changed_files(base: str) -> list[str]:
    out = subprocess.run(
        (
            ["git", "ls-files"]
            if base == "ALL"
            else ["git", "diff", "--name-only", f"{base}...HEAD"]
        ),
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return [line for line in out.splitlines() if line]


def read_text(path: str) -> str:
    try:
        return Path(path).read_text()
    except OSError:
        return ""


def base_text(base: str, path: str) -> str:
    out = subprocess.run(
        ["git", "show", f"{base}:{path}"], capture_output=True, text=True
    )
    return out.stdout if out.returncode == 0 else ""


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0] if __doc__ else None
    )
    parser.add_argument(
        "base", help="git ref to diff against, or ALL for every tracked file"
    )
    parser.add_argument(
        "--event", default="", help="the workflow's event name (GITHUB_EVENT_NAME)"
    )
    parser.add_argument(
        "--ref", default="", help="the workflow's ref name (GITHUB_REF_NAME)"
    )
    args = parser.parse_args()
    try:
        files = queue_changed_files() if args.event == "merge_group" else changed_files(args.base)
        result = scope(
            files,
            lambda path: Path(path).is_file(),
            read_text,
            cmocka_paths=repo_cmocka_source_paths(Path(".")),
            event=args.event,
            ref=args.ref,
        )
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        if args.event != "merge_group":
            raise
        print(f"::warning::Cannot resolve merge-group scope; selecting everything: {error}", file=sys.stderr)
        result = Scope(
            core=True, macos=True, windows=True, qt=True, tier2=True, full=True,
            qt_sdk=True, cross_targets=",".join(sorted(CROSS_ALIASES.values())),
            cross_lint=True, windows_link=True, cmocka_link=True,
        )
    lines = [f"{k}={str(v).lower()}" for k, v in vars(result).items()]
    print("\n".join(lines))
    if out := os.environ.get("GITHUB_OUTPUT"):
        with open(out, "a") as f:
            f.write("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
