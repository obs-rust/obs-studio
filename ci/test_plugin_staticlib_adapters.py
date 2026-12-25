#!/usr/bin/env -S uv run --script
"""Check that a plugin's Rust staticlib names no libobs-internal adapter (#7029).

uv run ci/test_plugin_staticlib_adapters.py --archive PATH --readobj llvm-readobj

win-asio links the obs-asio-native staticlib next to libobs's import library.
libobs defines the WASAPI monitor, playback, probe and device enumeration
adapters (`wasapi_monitor_*`, `wasapi_playback_*`, `wasapi_probe_*`,
`wasapi_enum_*`) hidden, so an archive member that references one fails the
plugin's MSVC link with LNK2001 once COFF selection pulls the member in,
which depends on how the codegen units fall. Only the release build links the
plugin, so this probe reads the archive itself: no member may reference one
of those names at all.

No member may define `DllMain` either (#7840). libobs exports its own from Rust, and
lld-link takes the first definition it sees: as the plugin's entry point, it
pulled most of obs-util into win-asio. link.exe takes the CRT's default instead.

`ci/windows_link_check.py` runs it on the Windows
build of obs-asio-native, with soldr's llvm-readobj (its LLVM bundle has no
llvm-nm).
"""

from __future__ import annotations

import argparse
import re
import subprocess
import unittest
from pathlib import Path

# Name prefixes of C adapters that only libobs defines, hidden.
LIBOBS_ADAPTER = re.compile(r"(?:wasapi_monitor|wasapi_playback|wasapi_probe|wasapi_enum)_\w+")


def adapter_references(dump: str) -> list[str]:
    """Return `member: symbol` for each undefined libobs-internal adapter.

    `dump` is `llvm-readobj --symbols` output for a COFF archive.
    """
    references = []
    member = None
    name = None
    for raw in dump.splitlines():
        line = raw.strip()
        if line.startswith("File: "):
            member = line.removeprefix("File: ")
        elif line.startswith("Name: "):
            name = line.removeprefix("Name: ")
        elif line.startswith("Section: "):
            if name is None:
                raise ValueError(f"symbol section without a name in {member}")
            if line.startswith("Section: IMAGE_SYM_UNDEFINED") and LIBOBS_ADAPTER.fullmatch(name):
                references.append(f"{member}: {name}")
            name = None
    return references


def entry_points(dump: str) -> list[str]:
    """Return each member that defines `DllMain`, from the same dump."""
    members = []
    member = None
    name = None
    for raw in dump.splitlines():
        line = raw.strip()
        if line.startswith("File: "):
            member = line.removeprefix("File: ")
        elif line.startswith("Name: "):
            name = line.removeprefix("Name: ")
        elif line.startswith("Section: "):
            if name == "DllMain" and not line.startswith("Section: IMAGE_SYM_UNDEFINED"):
                members.append(f"{member}: DllMain")
            name = None
    return members


def record(member: str, name: str, section: str) -> str:
    return f"File: {member}\nSymbols [\n  Symbol {{\n    Name: {name}\n    Value: 0\n    Section: {section}\n  }}\n]\n"


UNDEFINED = "IMAGE_SYM_UNDEFINED (0)"


class PluginStaticlibAdapterTests(unittest.TestCase):
    def test_wasapi_monitor_adapter_is_rejected(self) -> None:
        dump = record("obs_asio.lib(obs_audio_monitoring-abc.cgu.4.rcgu.o)", "wasapi_monitor_get_device", UNDEFINED)
        self.assertEqual(
            adapter_references(dump), ["obs_asio.lib(obs_audio_monitoring-abc.cgu.4.rcgu.o): wasapi_monitor_get_device"]
        )

    def test_wasapi_probe_adapter_is_rejected(self) -> None:
        dump = record("obs_asio.lib(m.o)", "wasapi_probe_query_client3", UNDEFINED)
        self.assertEqual(adapter_references(dump), ["obs_asio.lib(m.o): wasapi_probe_query_client3"])

    def test_wasapi_playback_adapter_is_rejected(self) -> None:
        dump = record("obs_asio.lib(p.o)", "wasapi_playback_push_packet", UNDEFINED)
        self.assertEqual(adapter_references(dump), ["obs_asio.lib(p.o): wasapi_playback_push_packet"])

    def test_wasapi_enum_adapter_is_rejected(self) -> None:
        dump = record("obs_asio.lib(e.o)", "wasapi_enum_friendly_name", UNDEFINED)
        self.assertEqual(adapter_references(dump), ["obs_asio.lib(e.o): wasapi_enum_friendly_name"])

    def test_defined_exported_and_mangled_names_are_allowed(self) -> None:
        dump = "".join(
            [
                record("obs_asio.lib(a.o)", "wasapi_monitor_get_device", ".text (3)"),
                record("obs_asio.lib(a.o)", "blog", UNDEFINED),
                record("obs_asio.lib(a.o)", "__imp_CoCreateInstance", UNDEFINED),
                record("obs_asio.lib(a.o)", "_RNvCs_wasapi_monitor_helper", UNDEFINED),
            ]
        )
        self.assertEqual(adapter_references(dump), [])

    def test_a_dll_entry_point_is_rejected(self) -> None:
        dump = record("obs_asio.lib(obs_util-abc.cgu.02.rcgu.o)", "DllMain", ".text$unlikely (5)")
        self.assertEqual(entry_points(dump), ["obs_asio.lib(obs_util-abc.cgu.02.rcgu.o): DllMain"])

    def test_a_dll_entry_point_reference_and_other_names_are_allowed(self) -> None:
        dump = record("obs_asio.lib(a.o)", "DllMain", UNDEFINED) + record("obs_asio.lib(a.o)", "dllmain", ".text (3)")
        self.assertEqual(entry_points(dump), [])

    def test_section_without_name_is_rejected(self) -> None:
        with self.assertRaisesRegex(ValueError, "without a name"):
            adapter_references("File: a.o\n  Section: IMAGE_SYM_UNDEFINED (0)\n")


def check_archive(archive: Path, readobj: str) -> list[str]:
    """Return the archive's adapter references and entry points; fail closed on an empty dump."""
    result = subprocess.run(
        [readobj, "--symbols", str(archive)],
        check=True,
        capture_output=True,
        text=True,
    )
    if "IMAGE_SYM_UNDEFINED" not in result.stdout:
        raise ValueError(f"{archive} lists no undefined COFF symbols; wrong tool or an empty archive")
    return adapter_references(result.stdout) + entry_points(result.stdout)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--readobj", default="llvm-readobj")
    args, rest = parser.parse_known_args()
    if args.archive is None:
        unittest.main(argv=[__file__, *rest])
    else:
        try:
            references = check_archive(args.archive, args.readobj)
        except ValueError as error:
            parser.error(str(error))
        if references:
            parser.exit(1, f"{args.archive} references libobs-internal adapters or defines DllMain:\n" + "\n".join(references) + "\n")
        print(f"{args.archive.name}: no libobs-internal adapter references, no DllMain")
