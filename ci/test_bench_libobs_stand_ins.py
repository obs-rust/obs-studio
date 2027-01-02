#!/usr/bin/env -S uv run --script
"""The port_comparison bench defines the libobs functions its oracles name (#3025).

    uv run python -m unittest ci/test_bench_libobs_stand_ins.py

The C ABI shims of obs-output, obs-hotkey, obs-source and obs-core, and the
oracles (rust/obs-c-oracle/oracle/), call these libobs functions by their
libobs names; the cargo tests that link them define stand-ins. The bench links
the same shims and oracle. On Linux and macOS the linker leaves the unused
callers out, but lld-link on Windows reports each name as an undefined symbol,
so the bench did not build there (#3025, #6150). No bench calls them: the
bench's stand-ins only abort.

A stand-in is only safe while nothing else in the bench binary defines the
name. Some of these names are exported by workspace crates the bench does not
link (obs-source-seam needs libobs's hidden seams, so it cannot be linked);
those still need the stand-in. A name exported by a crate the bench *does*
link would be a duplicate definition, so the check follows the bench's actual
dependency graph rather than every workspace crate.

Linux CI cannot link for Windows, so this test checks the source; the
Windows build (`soldr cargo bench -p obs-c-oracle --bench port_comparison
--no-run`) is the check that counts.
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "rust/obs-c-oracle/benches/port_comparison.rs"

# The missing-files Rust shims are cheap to link (obs-util's allocator only),
# so the bench anchors that real unit instead of standing in for it (#6150).
LINKED_REAL_EXPORTS = (
    "obs_missing_files_count",
    "obs_missing_files_create",
    "obs_missing_files_destroy",
)

# The undefined symbols lld-link reported for the bench with /ERRORLIMIT:0 (#3025).
# obs_hotkey_binding_press() and _release() are absent: #3075 exports the real
# shims from obs-hotkey, so a stand-in here is a duplicate definition (#3112).
# Binding getters are absent too: #3851 exports their real Rust shims.
# Identity getters are absent: #3924 exports their real Rust shims.
# The encoder packet copy and release are absent: #4650 exports them from
# obs-encoder, which the bench links through obs-data.
# The encoder name getter is absent too: #5253 exports it from obs-encoder;
# the synthetic interleaver replaces only its private name seam.
# The key-name store is absent: #5321 exports it from obs-hotkey (hidden in
# libobs, defined by the workspace). The output name getter is absent as
# well: #5302 exports it from obs-output, and the interleaver names its
# output through a private seam too. The encoder group started count is
# absent: #5319 exports it from obs-output, and the oracle defines its
# private adapters (oracle/encoder_group_num_started.c). The encoder
# interleave info is absent: #7378 exports it from obs-output, and the
# oracle defines its private adapters (oracle/encoder_interleave_info.c).
# The binding removal seam is absent: #6991 exports it from obs-hotkey; the
# bench stands in for the storage adapter it calls, which the cargo tests
# define and the oracle compiles under its own names.
# The pair call wrapper is absent: #7359 exports it from obs-hotkey; the
# bench stands in for the call-snapshot accessor it calls, which stays C
# (obs-hotkey.c.h) and the cargo tests define.
SYMBOLS = (
    "obs_hotkey_binding_fields",
    "obs_hotkey_identity_fields",
    "obs_hotkey_key_is_pressed",
    "obs_hotkey_pair_call_fields",
    "obs_hotkey_pair_fields",
    "obs_hotkey_seam_add_binding",
    "obs_hotkey_seam_context_count",
    "obs_hotkey_seam_encoder_context",
    "obs_hotkey_seam_enum_bindings",
    "obs_hotkey_seam_find",
    "obs_hotkey_seam_find_pair",
    "obs_hotkey_seam_lock",
    "obs_hotkey_seam_output_context",
    "obs_hotkey_seam_pair_id",
    "obs_hotkey_remove_bindings_count",
    "obs_hotkey_remove_bindings_id",
    "obs_hotkey_remove_bindings_pressed",
    "obs_hotkey_remove_bindings_release",
    "obs_hotkey_remove_bindings_move",
    "obs_hotkey_remove_bindings_truncate",
    "obs_hotkey_seam_saved_volume_keys_swapped",
    "obs_hotkey_seam_service_context",
    "obs_hotkey_seam_signal",
    "obs_hotkey_seam_source_context",
    "obs_hotkey_seam_unlock",
    "obs_hotkeys_mutex_lock",
    "obs_hotkeys_mutex_unlock",
    "obs_output_caption_track_fields",
    "obs_output_delay_can_begin_data_capture",
    "obs_output_delay_fields",
    "obs_output_delay_signal",
    "obs_output_delay_initialize_encoders",
    "obs_output_delay_active",
    "obs_output_delay_ready",
    "obs_output_delay_reset_lock",
    "obs_output_delay_reset_unlock",
    "obs_output_interleave_active",
    "obs_output_interleave_add_caption",
    "obs_output_interleave_encoder_name",
    "obs_output_interleave_fields",
    "obs_output_interleave_first_audio_encoder_index",
    "obs_output_interleave_first_video_encoder_index",
    "obs_output_interleave_output_name",
    # #6150: the obs-source audio-settings shims, the transition slots, the
    # hotkey binding/identity accessors and obs-core's module search. Their
    # real Rust units are not in the bench's link graph (obs-source-seam needs
    # libobs's hidden seams) or the accessors are C-side, so the bench stands
    # in for each. The missing-files names are absent: that Rust crate is
    # cheap to link and the bench anchors the real unit (LINKED_REAL_EXPORTS).
    "obs_host_add_module_extension",
    "obs_windows_log_processor_info",
    "obs_windows_log_admin_status",
    "obs_windows_log_security_products",
    "obs_windows_log_conflicting_software",
    "obs_hotkey_binding_count_fields",
    "obs_hotkey_identity_slot",
    "obs_source_get_volume",
    "obs_source_muted",
    "obs_source_set_volume",
    "obs_transition_enum_sources",
)

# Oracle hooks: names an oracle file (rust/obs-c-oracle/oracle/) redirects a
# libobs call to and leaves for the cargo test to define. They are not libobs
# names, so no shim declares them. lld-link reported the delay clock once
# output_delay.c came into the bench with another of its symbols (#7369).
ORACLE_HOOKS = ("oracle_output_delay_clock_ns",)
ORACLE = ROOT / "rust/obs-c-oracle/oracle"


def _workspace_packages() -> dict[Path, tuple[str, dict]]:
    """Every workspace member, keyed by its resolved directory."""
    packages = {}
    for path in sorted(ROOT.glob("rust/*/Cargo.toml")):
        manifest = tomllib.loads(path.read_text())
        packages[path.parent.resolve()] = (manifest["package"]["name"], manifest)
    return packages


def _path_dependencies(
    directory: Path, manifest: dict, include_dev: bool
) -> set[Path]:
    """The workspace directories this manifest's path dependencies name."""
    sections = ["dependencies", "build-dependencies"]
    if include_dev:
        sections.append("dev-dependencies")
    tables = [manifest, *manifest.get("target", {}).values()]
    resolved = set()
    for table in tables:
        for section in sections:
            for spec in table.get(section, {}).values():
                if isinstance(spec, dict) and "path" in spec:
                    resolved.add((directory / spec["path"]).resolve())
    return resolved


def _linked_workspace_crates() -> set[str]:
    """The workspace crates in the bench binary, by package name.

    A bench is a dev target of obs-c-oracle, so its own dependencies, build
    dependencies and dev-dependencies are linked; a dependency crate adds only
    its normal and build dependencies. The dev-dependencies of a dependency
    (obs-data's, for example) never reach the bench binary.
    """
    packages = _workspace_packages()
    root = next(
        (directory, manifest)
        for directory, (name, manifest) in packages.items()
        if name == "obs-c-oracle"
    )
    seen: set[str] = set()
    todo = [root]
    while todo:
        directory, manifest = todo.pop()
        name = manifest["package"]["name"]
        if name in seen:
            continue
        seen.add(name)
        include_dev = name == "obs-c-oracle"
        for dep in _path_dependencies(directory, manifest, include_dev):
            if dep in packages:
                todo.append((dep, packages[dep][1]))
    return seen


def _exports_by_crate() -> dict[str, set[str]]:
    """Every `#[unsafe(no_mangle)] extern "C"` function each crate exports."""
    exports = {}
    for path in sorted(ROOT.glob("rust/*/Cargo.toml")):
        name = tomllib.loads(path.read_text())["package"]["name"]
        found = set()
        for source in sorted((path.parent / "src").rglob("*.rs")):
            found.update(
                re.findall(
                    r"#\[unsafe\(no_mangle\)\]\s*(?:pub\s+)?(?:unsafe\s+)?extern \"C\" fn (\w+)\(",
                    source.read_text(),
                )
            )
        exports[name] = found
    return exports


def _defines(text: str, symbol: str) -> bool:
    """Whether C source `text` holds a function definition of `symbol`."""
    return re.search(rf"^\w[\w \t*]*\b{symbol}\([^;]*\)\s*\{{", text, re.M) is not None


class BenchStandInsTest(unittest.TestCase):
    def test_every_symbol_has_an_exported_definition(self):
        text = BENCH.read_text()
        for symbol in SYMBOLS + ORACLE_HOOKS:
            with self.subTest(symbol=symbol):
                pattern = rf"#\[unsafe\(no_mangle\)\]\s*(pub\s+)?(unsafe\s+)?extern \"C\" fn {symbol}\("
                self.assertRegex(text, pattern)

    def test_every_symbol_is_still_declared_by_a_shim(self):
        # A symbol a shim no longer declares needs no stand-in: drop it here
        # and in the bench, so the list does not grow stale.
        shims = "".join(path.read_text() for path in sorted(ROOT.glob("rust/*/src/ffi/**/*.rs")))
        for symbol in SYMBOLS:
            with self.subTest(symbol=symbol):
                self.assertRegex(shims, rf"\bfn {symbol}\(")

    def test_every_oracle_hook_is_still_left_to_the_test(self):
        # A hook no oracle file redirects to any more needs no stand-in, and
        # one an oracle file now defines would be a duplicate definition.
        sources = {path: path.read_text() for path in sorted(ORACLE.glob("*.c"))}
        for symbol in ORACLE_HOOKS:
            with self.subTest(symbol=symbol):
                self.assertTrue(
                    any(re.search(rf"^#define \w+ {symbol}$", text, re.M) for text in sources.values()),
                    f"no oracle file redirects to {symbol}; drop its stand-in",
                )
                for path, text in sources.items():
                    self.assertFalse(
                        _defines(text, symbol),
                        f"{path.name} defines {symbol}; drop its stand-in",
                    )

    def test_definition_check_sees_past_a_file_header(self):
        # Oracle files open with a comment and includes, so the check must
        # match a definition on any line, not only at byte zero (#7372).
        symbol = ORACLE_HOOKS[0]
        header = "/* oracle */\n#include <stdint.h>\n\n"
        self.assertTrue(_defines(f"uint64_t {symbol}(void) {{ return 1; }}\n", symbol))
        self.assertTrue(_defines(f"{header}uint64_t {symbol}(void) {{ return 1; }}\n", symbol))
        self.assertTrue(_defines(f"{header}uint64_t {symbol}(void)\n{{\n\treturn 1;\n}}\n", symbol))
        self.assertFalse(_defines(f"{header}uint64_t {symbol}(void);\n", symbol))
        self.assertFalse(_defines(f"{header}#define os_gettime_ns {symbol}\n", symbol))

    def test_no_symbol_is_exported_by_a_linked_crate(self):
        # A stand-in is a definition of a name nothing else in the binary
        # defines. Once a port ships the real `#[no_mangle]` shim in a crate
        # the bench links, the binary holds two definitions of it, and
        # `rust-lld` (Linux and macOS) and `lld-link` (Windows) both refuse to
        # link: #3075 exported obs_hotkey_binding_press()/_release() and the
        # bench stopped building (#3112). No bench build runs in PR CI, so
        # this test is the gate. Exports of crates the bench does not link
        # (obs-source-seam) are not duplicates and keep their stand-in.
        linked = _linked_workspace_crates()
        exports = _exports_by_crate()
        for symbol in SYMBOLS + ORACLE_HOOKS:
            with self.subTest(symbol=symbol):
                owners = sorted(
                    name for name in linked if symbol in exports.get(name, set())
                )
                self.assertEqual(
                    owners,
                    [],
                    f"{symbol} is exported by linked crate(s) {', '.join(owners)}; "
                    f"drop its stand-in from {BENCH.relative_to(ROOT)} and from SYMBOLS",
                )

    def test_module_extension_uses_the_real_windows_host(self):
        # The other platforms still supply this hook from libobs C.
        shim = ROOT / "rust/obs-core/src/ffi/win_paths.rs"
        self.assertIn("#![cfg(windows)]", shim.read_text())
        self.assertIn("get_module_extension", _exports_by_crate()["obs-core"])
        self.assertRegex(
            BENCH.read_text(),
            r'#\[cfg\(not\(windows\)\)\]\s*#\[unsafe\(no_mangle\)\]\s*'
            r'pub extern "C" fn get_module_extension\(',
        )

    def test_every_linked_real_unit_is_anchored(self):
        # #6150: the missing-files shims are cheap enough to link for real, so
        # they have no stand-in. Their crate must stay in the bench's link
        # graph and the bench must reference each export, or lld-link reports
        # the name undefined again.
        text = BENCH.read_text()
        linked = _linked_workspace_crates()
        exports = _exports_by_crate()
        for symbol in LINKED_REAL_EXPORTS:
            with self.subTest(symbol=symbol):
                self.assertRegex(
                    text,
                    rf"=\s*{symbol};",
                    f"{symbol} is not anchored in {BENCH.relative_to(ROOT)}",
                )
                owners = sorted(
                    name for name in linked if symbol in exports.get(name, set())
                )
                self.assertEqual(
                    len(owners),
                    1,
                    f"{symbol} must come from one linked workspace crate, not {owners}",
                )


if __name__ == "__main__":
    unittest.main()
