#!/usr/bin/env -S uv run --script
"""Enforce build.rs rerun-if-changed, env-watch, and write-if-changed hygiene (#8223).

Usage:
    uv run python -m unittest ci/test_build_script_hygiene.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST_DIR = ROOT / "rust"

# Cargo automatically invalidates build scripts when these built-in variables
# change, so scripts do not need explicit cargo:rerun-if-env-changed directives
# for them.
CARGO_BUILTIN_ENV_VARS = frozenset(
    {
        "CARGO_MANIFEST_DIR",
        "OUT_DIR",
        "HOST",
        "TARGET",
        "OPT_LEVEL",
        "DEBUG",
        "PROFILE",
        "NUM_JOBS",
        "CARGO_PKG_NAME",
        "CARGO_PKG_VERSION",
    }
)
CARGO_BUILTIN_PREFIXES = ("CARGO_CFG_", "CARGO_FEATURE_", "DEP_")

_PATH_MOD_RE = re.compile(r'#\[path\s*=\s*"([^"]+)"\]\s*(?:pub\s+)?mod\s+\w+\s*;')
_RERUN_CHANGED_RE = re.compile(r'cargo:rerun-if-changed=([^"\n]*)')
_RERUN_ENV_RE = re.compile(r'cargo:rerun-if-env-changed=([^"\n]*)')
_ENV_VAR_CALL_RE = re.compile(r'\bstd::env::var(?:_os)?\(\s*"([A-Z0-9_]+)"\s*\)')
_ENV_LIST_RE = re.compile(r'for\s+\w+\s+in\s+\[([^\]]+)\]\s*\{[^}]*std::env::var(?:_os)?\(', re.DOTALL)
_QUOTED_ENV_RE = re.compile(r'"([A-Z][A-Z0-9_]+)"')
_FS_WRITE_RE = re.compile(r'\b(?:std::)?fs::write\s*\(')
_WRITE_IF_CHANGED_DEF_RE = re.compile(r'\bfn\s+write_if_changed\b')
_ABS_RERUN_LITERAL_RE = re.compile(r'^(?:/|[A-Za-z]:[\\/])')


def strip_line_comments(source: str) -> str:
    """Drop `//` comments so doc comments never trip hygiene patterns."""
    lines = []
    for line in source.splitlines():
        in_str = False
        escaped = False
        cut = len(line)
        i = 0
        while i < len(line):
            ch = line[i]
            if in_str:
                if escaped:
                    escaped = False
                elif ch == "\\":
                    escaped = True
                elif ch == '"':
                    in_str = False
            elif ch == '"':
                in_str = True
            elif ch == "/" and i + 1 < len(line) and line[i + 1] == "/":
                cut = i
                break
            i += 1
        lines.append(line[:cut])
    return "\n".join(lines)


def strip_write_if_changed_bodies(source: str) -> tuple[str, list[str]]:
    """Separate `fn write_if_changed(...) { ... }` bodies from the rest of the file."""
    bodies: list[str] = []
    out: list[str] = []
    pos = 0
    for match in _WRITE_IF_CHANGED_DEF_RE.finditer(source):
        start = match.start()
        if start < pos:
            continue
        brace = source.find("{", match.end())
        if brace == -1:
            continue
        depth = 0
        end = brace
        while end < len(source):
            if source[end] == "{":
                depth += 1
            elif source[end] == "}":
                depth -= 1
                if depth == 0:
                    end += 1
                    break
            end += 1
        out.append(source[pos:start])
        bodies.append(source[brace:end])
        pos = end
    out.append(source[pos:])
    return "".join(out), bodies


def collect_script_sources(build_rs: Path) -> dict[Path, str]:
    """Read `build.rs` and any crate-local `#[path = "..."] mod ...;` helper it includes."""
    sources: dict[Path, str] = {}
    queue = [build_rs]
    crate_dir = build_rs.parent.resolve()
    while queue:
        path = queue.pop(0)
        resolved = path.resolve()
        if resolved in sources or not path.is_file():
            continue
        text = path.read_text(encoding="utf-8")
        sources[resolved] = text
        for rel in _PATH_MOD_RE.findall(strip_line_comments(text)):
            candidate = (path.parent / rel).resolve()
            if candidate.is_relative_to(crate_dir) and candidate.is_file():
                queue.append(candidate)
    return sources


def is_cargo_builtin_env(name: str) -> bool:
    return name in CARGO_BUILTIN_ENV_VARS or name.startswith(CARGO_BUILTIN_PREFIXES)


def _check_rerun_changed(label: str, clean: str) -> list[str]:
    errors: list[str] = []
    rerun_targets = _RERUN_CHANGED_RE.findall(clean)
    if not rerun_targets:
        errors.append(f"{label}: missing cargo:rerun-if-changed= directive (triggers full-package mtime scan)")
    elif "build.rs" not in rerun_targets:
        errors.append(f"{label}: missing explicit cargo:rerun-if-changed=build.rs")
    for target in rerun_targets:
        stripped = target.strip()
        if stripped in {".", "./"}:
            errors.append(f"{label}: bare package-root watch cargo:rerun-if-changed={stripped}")
        if _ABS_RERUN_LITERAL_RE.match(stripped):
            errors.append(f"{label}: hardcoded absolute path in cargo:rerun-if-changed={stripped}")
    return errors


def _check_write_if_changed(label: str, clean: str) -> list[str]:
    errors: list[str] = []
    outside_helper, helper_bodies = strip_write_if_changed_bodies(clean)
    if _FS_WRITE_RE.search(outside_helper):
        errors.append(
            f"{label}: unconditional std::fs::write(...) outside write_if_changed helper (touches OUT_DIR mtime)"
        )
    for body in helper_bodies:
        if "read(" not in body:
            errors.append(f"{label}: write_if_changed helper must read existing bytes before writing")
    return errors


def _check_env_watches(label: str, clean: str) -> list[str]:
    watched_envs = set(_RERUN_ENV_RE.findall(clean))
    dynamic_env_watch = any("{" in entry or entry == "" for entry in watched_envs)
    read_envs = set(_ENV_VAR_CALL_RE.findall(clean))
    for match in _ENV_LIST_RE.finditer(clean):
        read_envs.update(_QUOTED_ENV_RE.findall(match.group(1)))
    return [
        f"{label}: reads env var {env_name} without cargo:rerun-if-env-changed={env_name}"
        for env_name in sorted(read_envs)
        if not is_cargo_builtin_env(env_name) and env_name not in watched_envs and not dynamic_env_watch
    ]


def check_script_text(label: str, combined_source: str) -> list[str]:
    """Return hygiene violations for a build script (plus its local helper modules)."""
    clean = strip_line_comments(combined_source)
    return (
        _check_rerun_changed(label, clean)
        + _check_write_if_changed(label, clean)
        + _check_env_watches(label, clean)
    )


class BuildScriptHygieneTest(unittest.TestCase):
    def test_detector_catches_hygiene_violations(self):
        self.assertEqual(
            check_script_text(
                "good/build.rs",
                'fn main() {\n'
                '    println!("cargo:rerun-if-changed=build.rs");\n'
                '    println!("cargo:rerun-if-env-changed=CUSTOM_FLAG");\n'
                '    let _ = std::env::var("CUSTOM_FLAG");\n'
                '}\n'
                'fn write_if_changed(p: &std::path::Path, b: &[u8]) {\n'
                '    if std::fs::read(p).ok().as_deref() == Some(b) { return; }\n'
                '    let _ = std::fs::write(p, b);\n'
                '}\n',
            ),
            [],
        )
        missing_rerun = check_script_text("bad/build.rs", "fn main() {}")
        self.assertTrue(any("missing cargo:rerun-if-changed=" in e for e in missing_rerun), missing_rerun)

        missing_self = check_script_text(
            "bad/build.rs", 'fn main() { println!("cargo:rerun-if-changed=foo.c"); }'
        )
        self.assertTrue(any("cargo:rerun-if-changed=build.rs" in e for e in missing_self), missing_self)

        bare_dot = check_script_text(
            "bad/build.rs",
            'fn main() { println!("cargo:rerun-if-changed=build.rs"); println!("cargo:rerun-if-changed=."); }',
        )
        self.assertTrue(any("bare package-root watch" in e for e in bare_dot), bare_dot)

        abs_path = check_script_text(
            "bad/build.rs",
            'fn main() { println!("cargo:rerun-if-changed=build.rs"); println!("cargo:rerun-if-changed=/tmp/x.h"); }',
        )
        self.assertTrue(any("hardcoded absolute path" in e for e in abs_path), abs_path)

        unconditional_write = check_script_text(
            "bad/build.rs",
            'fn main() { println!("cargo:rerun-if-changed=build.rs"); std::fs::write("out", "x").unwrap(); }',
        )
        self.assertTrue(any("unconditional std::fs::write" in e for e in unconditional_write), unconditional_write)

        missing_env = check_script_text(
            "bad/build.rs",
            'fn main() { println!("cargo:rerun-if-changed=build.rs"); let _ = std::env::var("SDKROOT"); }',
        )
        self.assertTrue(any("SDKROOT" in e for e in missing_env), missing_env)

    def test_all_workspace_build_scripts_follow_hygiene_rules(self):
        scripts = sorted(RUST_DIR.glob("*/build.rs"))
        self.assertGreaterEqual(len(scripts), 10, "expected all workspace rust/*/build.rs scripts")
        errors: list[str] = []
        for build_rs in scripts:
            rel = build_rs.relative_to(ROOT).as_posix()
            combined = "\n".join(collect_script_sources(build_rs).values())
            errors.extend(check_script_text(rel, combined))
        self.assertEqual(errors, [], "\n" + "\n".join(errors))

    def test_targeted_build_script_contracts(self):
        mcp_combined = "\n".join(
            collect_script_sources(RUST_DIR / "obs-mcp-module/build.rs").values()
        )
        self.assertIn("cargo:rerun-if-changed=build.rs", mcp_combined)
        self.assertIn("cargo:rerun-if-changed=src/platform/link.rs", mcp_combined)
        self.assertIn("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS", mcp_combined)

        hotkey = (RUST_DIR / "obs-hotkey/build.rs").read_text(encoding="utf-8")
        self.assertIn("cargo:rerun-if-changed=../../libobs/obs-hotkeys.h", hotkey)

        studio = (RUST_DIR / "obs-studio-rust/build.rs").read_text(encoding="utf-8")
        self.assertIn("cargo:rerun-if-changed=../obs-build/registration_modules.rs", studio)
        self.assertIn("cargo:rerun-if-changed=../obs-build/tests/native/registration", studio)

        data = (RUST_DIR / "obs-data/build.rs").read_text(encoding="utf-8")
        self.assertIn("cargo:rerun-if-changed=../obs-c-oracle/vendor/jansson/src/jansson.h", data)
        self.assertIn(
            "cargo:rerun-if-changed=../obs-c-oracle/vendor/jansson/src/jansson_config.h", data
        )

        opengl = (RUST_DIR / "obs-graphics-opengl/build.rs").read_text(encoding="utf-8")
        self.assertNotIn('cargo:rerun-if-changed=../../deps/glad"', opengl)
        self.assertIn("cargo:rerun-if-changed=../../deps/glad/src/glad.c", opengl)
        self.assertIn("cargo:rerun-if-changed=../../deps/glad/include", opengl)

        oracle = (RUST_DIR / "obs-c-oracle/build.rs").read_text(encoding="utf-8")
        self.assertIn("oracle_incremental::compute_oracle_input_hash", oracle)
        for directive in (
            "cargo:rerun-if-changed=build.rs",
            "cargo:rerun-if-changed=../../shared/happy-eyeballs",
            "cargo:rerun-if-changed=../../deps/glad",
            "cargo:rerun-if-changed=../../deps/libcaption",
            "cargo:rerun-if-changed=../../deps/w32-pthreads",
            "cargo:rerun-if-env-changed=SDKROOT",
            "cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET",
        ):
            self.assertIn(directive, oracle)


if __name__ == "__main__":
    unittest.main()
