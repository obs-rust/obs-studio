#!/usr/bin/env -S uv run --script
"""Dead-seam guard archive generator and PE verifier for standalone Windows Rust tests.

Why this exists (#5975):
With Cargo's default release codegen-units (16), rustc packs multiple unrelated
modules of a crate into one `.rcgu.o` archive member inside `libobs_rust.lib`.
On ELF (`-Wl,--gc-sections`) and Mach-O (`-Wl,-dead_strip`), dead-section GC
discards unreachable functions from a loaded archive member before reporting
undefined symbols. On COFF (`lld-link` and MSVC `link.exe`), however, symbol
resolution rejects undefined symbols in dead COMDATs *before* `/OPT:REF` runs.

To give standalone Windows Rust-static tests the same dead-stripping semantics
as Linux and macOS without hiding real live undefined symbols:
1. `generate` scans `libobs_rust.lib` for undefined OBS C seam symbols and
   writes a COFF `.lib` archive with one discardable COMDAT `.obsdead` `.obj`
   member per symbol (linked *last*, after all real support and native libs).
2. The linker links each standalone test with `/INCREMENTAL:NO /OPT:REF`.
   Any guard stub referenced only by dead Rust functions is discarded by
   `/OPT:REF`, leaving no `.obsdead` section in the output `.exe`.
3. `verify` inspects the linked `.exe`. If a `.obsdead` section survived, a
   *live* code path referenced an unresolved seam symbol; `verify` deletes the
   broken `.exe`, prints every leaked symbol name, and exits non-zero.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import struct
import sys
import tempfile

# COFF machine types and their matching trap opcodes.
MACHINE_AMD64 = 0x8664
MACHINE_ARM64 = 0xAA64
MACHINE_I386 = 0x014C

TRAP_OPCODES: dict[int, bytes] = {
    MACHINE_AMD64: b"\x0f\x0b",  # ud2
    MACHINE_ARM64: b"\x00\x00\x20\xd4",  # brk #0
    MACHINE_I386: b"\x0f\x0b",  # ud2
}

# COFF section characteristics for a discardable COMDAT code section.
IMAGE_SCN_CNT_CODE = 0x00000020
IMAGE_SCN_LNK_COMDAT = 0x00001000
IMAGE_SCN_ALIGN_4BYTES = 0x00300000
IMAGE_SCN_MEM_EXECUTE = 0x20000000
IMAGE_SCN_MEM_READ = 0x40000000
OBSDEAD_CHARS = (
    IMAGE_SCN_CNT_CODE
    | IMAGE_SCN_LNK_COMDAT
    | IMAGE_SCN_ALIGN_4BYTES
    | IMAGE_SCN_MEM_EXECUTE
    | IMAGE_SCN_MEM_READ
)
IMAGE_SYM_CLASS_EXTERNAL = 2
IMAGE_SYM_CLASS_STATIC = 3
IMAGE_COMDAT_SELECT_NODUPLICATES = 1

# Standard ISO C libc/libm symbols resolved from MSVCRT/UCRT via /DEFAULTLIB
# (searched *after* explicit command-line `.lib` inputs in COFF).
CRT_SYMBOLS: frozenset[str] = frozenset(
    {
        "abort",
        "abs",
        "acos",
        "acosf",
        "asin",
        "asinf",
        "atan",
        "atan2",
        "atan2f",
        "atanf",
        "atexit",
        "atof",
        "atoi",
        "atol",
        "atoll",
        "bsearch",
        "calloc",
        "cbrt",
        "cbrtf",
        "ceil",
        "ceilf",
        "clearerr",
        "clock",
        "copysign",
        "copysignf",
        "cos",
        "cosf",
        "cosh",
        "coshf",
        "difftime",
        "div",
        "erf",
        "erfc",
        "erfcf",
        "erff",
        "exit",
        "exp",
        "exp2",
        "exp2f",
        "expf",
        "expm1",
        "expm1f",
        "fabs",
        "fabsf",
        "fclose",
        "fdim",
        "fdimf",
        "feof",
        "ferror",
        "fflush",
        "fgetc",
        "fgets",
        "floor",
        "floorf",
        "fma",
        "fmaf",
        "fmax",
        "fmaxf",
        "fmin",
        "fminf",
        "fmod",
        "fmodf",
        "fopen",
        "fprintf",
        "fputc",
        "fputs",
        "fread",
        "free",
        "freopen",
        "frexp",
        "frexpf",
        "fscanf",
        "fseek",
        "ftell",
        "fwrite",
        "getc",
        "getchar",
        "getenv",
        "gmtime",
        "hypot",
        "hypotf",
        "ilogb",
        "ilogbf",
        "isalnum",
        "isalpha",
        "iscntrl",
        "isdigit",
        "isgraph",
        "islower",
        "isprint",
        "ispunct",
        "isspace",
        "isupper",
        "iswalnum",
        "iswalpha",
        "iswdigit",
        "iswlower",
        "iswspace",
        "iswupper",
        "isxdigit",
        "labs",
        "ldexp",
        "ldexpf",
        "ldiv",
        "lgamma",
        "lgammaf",
        "llabs",
        "llrint",
        "llrintf",
        "llround",
        "llroundf",
        "localeconv",
        "localtime",
        "log",
        "log10",
        "log10f",
        "log1p",
        "log1pf",
        "log2",
        "log2f",
        "logb",
        "logbf",
        "logf",
        "lrint",
        "lrintf",
        "lround",
        "lroundf",
        "malloc",
        "mbrtowc",
        "mbstowcs",
        "mbtowc",
        "memchr",
        "memcmp",
        "memcpy",
        "memmove",
        "memset",
        "mktime",
        "modf",
        "modff",
        "nan",
        "nanf",
        "nearbyint",
        "nearbyintf",
        "nextafter",
        "nextafterf",
        "perror",
        "pow",
        "powf",
        "printf",
        "putc",
        "putchar",
        "puts",
        "qsort",
        "raise",
        "rand",
        "realloc",
        "remainder",
        "remainderf",
        "remove",
        "remquo",
        "remquof",
        "rename",
        "rewind",
        "rint",
        "rintf",
        "round",
        "roundf",
        "scalbn",
        "scalbnf",
        "scanf",
        "setbuf",
        "setlocale",
        "setvbuf",
        "signal",
        "sin",
        "sinf",
        "sinh",
        "sinhf",
        "snprintf",
        "sprintf",
        "sqrt",
        "sqrtf",
        "srand",
        "sscanf",
        "strcat",
        "strchr",
        "strcmp",
        "strcpy",
        "strcspn",
        "strerror",
        "strftime",
        "strlen",
        "strncat",
        "strncmp",
        "strncpy",
        "strpbrk",
        "strrchr",
        "strspn",
        "strstr",
        "strtod",
        "strtof",
        "strtok",
        "strtol",
        "strtoll",
        "strtoul",
        "strtoull",
        "system",
        "tan",
        "tanf",
        "tanh",
        "tanhf",
        "tgamma",
        "tgammaf",
        "time",
        "tmpfile",
        "tolower",
        "toupper",
        "towlower",
        "towupper",
        "trunc",
        "truncf",
        "ungetc",
        "vfprintf",
        "vprintf",
        "vsnprintf",
        "vsprintf",
        "wcrtomb",
        "wcscat",
        "wcschr",
        "wcscmp",
        "wcscpy",
        "wcslen",
        "wcsncmp",
        "wcsncpy",
        "wcsrchr",
        "wcsstr",
        "wcstombs",
        "wctomb",
        "wmemchr",
        "wmemcmp",
        "wmemcpy",
        "wmemmove",
        "wmemset",
    }
)

# Third-party native libraries linked transitively via OBS::libobs-native-dependencies
# (their `.lib` inputs can appear after direct target links in CMake's topological order).
EXTERNAL_DEP_PREFIXES: tuple[str, ...] = (
    "av_",
    "avcodec_",
    "avformat_",
    "avutil_",
    "caption_",
    "cea708_",
    "compress",
    "crc32",
    "deflate",
    "eia608_",
    "inflate",
    "json_",
    "pthread_",
    "swr_",
    "sws_",
    "uncompress",
)


def _read_coff_symbol_name(raw8: bytes, strtab: bytes) -> str:
    if raw8[:4] == b"\x00\x00\x00\x00":
        off = struct.unpack_from("<I", raw8, 4)[0]
        end = strtab.find(b"\x00", off)
        if end < 0:
            end = len(strtab)
        return strtab[off:end].decode("ascii", "replace")
    return raw8.rstrip(b"\x00").decode("ascii", "replace")


def _scan_coff_symtab(
    body: bytes,
    symoff: int,
    nsym: int,
    stride: int,
    fmt: str,
    defined: set[str],
    undef: set[str],
) -> None:
    strtab = body[symoff + nsym * stride :]
    i = 0
    while i < nsym:
        raw8, val, secnum, _typ, sclass, naux = struct.unpack_from(fmt, body, symoff + i * stride)
        if sclass == IMAGE_SYM_CLASS_EXTERNAL:
            sym = _read_coff_symbol_name(raw8, strtab)
            if secnum == 0 and val == 0:
                undef.add(sym)
            elif secnum > 0:
                defined.add(sym)
        i += 1 + naux


BIGOBJ_UUID = bytes.fromhex("c7a1ba0ee9d64a498f861d838d1c2e77")


class OpaqueObjectError(ValueError):
    """An archive member holds link-time code (MSVC /GL or LLVM bitcode), not COFF symbols."""


def _parse_coff_object(body: bytes, defined: set[str], undef: set[str]) -> int | None:
    if body.startswith(b"BC\xc0\xde"):
        raise OpaqueObjectError("LLVM bitcode member: link-time optimized objects have no COFF symbol table")
    if len(body) < 20:
        return None
    sig1, sig2 = struct.unpack_from("<HH", body, 0)
    if sig1 == 0 and sig2 == 0xFFFF:
        version, machine = struct.unpack_from("<HH", body, 4)
        if version == 0:
            # IMPORT_OBJECT_HEADER: a short import member, no seam definitions.
            return None
        if len(body) < 56 or version < 2 or body[12:28] != BIGOBJ_UUID:
            # ANON_OBJECT_HEADER (MSVC /GL): its undefined seams are invisible
            # here, so a guard built from it would miss them (LNK2001).
            raise OpaqueObjectError(
                "MSVC /GL member: link-time code generation objects have no COFF symbol table; "
                "build guarded archives without interprocedural optimization"
            )
        symoff, nsym = struct.unpack_from("<II", body, 44)
        _scan_coff_symtab(body, symoff, nsym, 20, "<8sIiHBB", defined, undef)
        return machine

    machine, _nsec, _ts, symoff, nsym, _optsz, _chars = struct.unpack_from("<HHIIIHH", body, 0)
    if symoff and nsym:
        _scan_coff_symtab(body, symoff, nsym, 18, "<8sIhHBB", defined, undef)
    return machine


def is_guardable_seam_symbol(sym: str) -> bool:
    """Return True if `sym` is an OBS C seam symbol eligible for dead-seam guarding."""
    if not sym:
        return False
    # Exclude DLL imports (__imp_*), CRT/compiler-rt/C++ mangled (_/?/$@), and Win32 PascalCase APIs.
    if sym.startswith("__imp_") or sym[0] in "_?$@" or sym[0].isupper():
        return False
    if sym in CRT_SYMBOLS:
        return False
    if sym.startswith(EXTERNAL_DEP_PREFIXES):
        return False
    return True


def scan_archives_undefined_seams(archives: list[Path]) -> tuple[int, list[str]]:
    """Return `(machine, sorted_guard_symbols)` across a primary archive and optional support archives.

    Only symbols defined in the primary archive (`archives[0]`, `libobs_rust.lib`)
    are excluded from the guard archive: optional per-feature C support archives
    are not linked by every standalone executable, so their definitions must
    still be guarded for executables that do not link them, while their
    undefined references are also collected so dead C support siblings do not
    fail COFF symbol resolution before `/OPT:REF`.
    """
    primary_defined: set[str] = set()
    undef: set[str] = set()
    machine: int | None = None

    for idx, archive in enumerate(archives):
        data = archive.read_bytes()
        if not data.startswith(b"!<arch>\n"):
            raise ValueError(f"{archive}: not a COFF archive")
        pos = 8
        member_defined: set[str] = primary_defined if idx == 0 else set()
        while pos < len(data):
            if pos % 2:
                pos += 1
            if pos + 60 > len(data):
                break
            hdr = data[pos : pos + 60]
            name = hdr[:16].decode("ascii", "replace").strip()
            size = int(hdr[48:58].decode("ascii").strip())
            body = data[pos + 60 : pos + 60 + size]
            pos += 60 + size
            if name in ("/", "//") or not body:
                continue
            try:
                member_machine = _parse_coff_object(body, member_defined, undef)
            except OpaqueObjectError as error:
                raise OpaqueObjectError(f"{archive} member {name}: {error}") from None
            if member_machine is not None and machine is None:
                machine = member_machine

    if machine is None:
        machine = MACHINE_AMD64
    symbols = sorted(s for s in (undef - primary_defined) if is_guardable_seam_symbol(s))
    return machine, symbols


def scan_archive_undefined_seams(archive: Path) -> tuple[int, list[str]]:
    """Return `(machine, sorted_guard_symbols)` from a single COFF `.lib` archive."""
    return scan_archives_undefined_seams([archive])


def _ar_header(name: bytes, size: int) -> bytes:
    if len(name) > 16:
        raise ValueError(f"archive member name exceeds 16 bytes: {name!r}")
    return (
        name.ljust(16, b" ")
        + b"0".ljust(12, b" ")
        + b"0".ljust(6, b" ")
        + b"0".ljust(6, b" ")
        + b"100644".ljust(8, b" ")
        + str(size).encode("ascii").ljust(10, b" ")
        + b"`\n"
    )


def make_coff_guard_object(symbol: str, machine: int) -> bytes:
    """Build a minimal COFF `.obj` defining `symbol` in a discardable COMDAT `.obsdead` section."""
    sym_bytes = symbol.encode("ascii")
    trap = TRAP_OPCODES.get(machine, TRAP_OPCODES[MACHINE_AMD64])
    # Embed trap instruction + NUL-terminated symbol name so `verify` can report
    # the exact live unresolved symbol(s) without needing a PDB or MAP file.
    raw = trap + sym_bytes + b"\x00"
    while len(raw) % 4:
        raw += b"\x00"

    raw_off = 20 + 40
    symtab_off = raw_off + len(raw)

    strtab = bytearray(4)
    if len(sym_bytes) <= 8:
        sym_name_field = sym_bytes.ljust(8, b"\x00")
    else:
        str_off = len(strtab)
        strtab += sym_bytes + b"\x00"
        sym_name_field = struct.pack("<II", 0, str_off)
    struct.pack_into("<I", strtab, 0, len(strtab))

    header = struct.pack("<HHIIIHH", machine, 1, 0, symtab_off, 3, 0, 0)
    sec_hdr = struct.pack("<8sIIIIIIHHI", b".obsdead", 0, 0, len(raw), raw_off, 0, 0, 0, 0, OBSDEAD_CHARS)
    sym0 = struct.pack("<8sIhHBB", b".obsdead", 0, 1, 0, IMAGE_SYM_CLASS_STATIC, 1)
    aux0 = struct.pack("<IHHIHB3s", len(raw), 0, 0, 0, 0, IMAGE_COMDAT_SELECT_NODUPLICATES, b"\x00\x00\x00")
    sym2 = struct.pack("<8sIhHBB", sym_name_field, 0, 1, 0, IMAGE_SYM_CLASS_EXTERNAL, 0)
    return header + sec_hdr + raw + sym0 + aux0 + sym2 + bytes(strtab)


def build_coff_guard_archive(symbols: list[str], machine: int) -> bytes:
    """Build a COFF `.lib` archive with First and Second Linker Members and one COMDAT `.obj` per symbol."""
    ordered = sorted(set(symbols))
    members = [(f"g{idx:05d}.obj/".encode("ascii"), make_coff_guard_object(sym, machine)) for idx, sym in enumerate(ordered)]
    count = len(ordered)
    str_blob = b"".join(sym.encode("ascii") + b"\x00" for sym in ordered)

    first_sz = 4 + 4 * count + len(str_blob)
    first_padded = first_sz + (first_sz % 2)
    second_sz = 4 + 4 * count + 4 + 2 * count + len(str_blob)
    second_padded = second_sz + (second_sz % 2)

    cursor = 8 + 60 + first_padded + 60 + second_padded
    offsets: list[int] = []
    for _mname, body in members:
        offsets.append(cursor)
        cursor += 60 + len(body) + (len(body) % 2)

    first_body = struct.pack(">I", count) + b"".join(struct.pack(">I", o) for o in offsets) + str_blob
    second_body = (
        struct.pack("<I", count)
        + b"".join(struct.pack("<I", o) for o in offsets)
        + struct.pack("<I", count)
        + b"".join(struct.pack("<H", i + 1) for i in range(count))
        + str_blob
    )

    out = bytearray(b"!<arch>\n")
    out += _ar_header(b"/", len(first_body)) + first_body + (b"\n" if len(first_body) % 2 else b"")
    out += _ar_header(b"/", len(second_body)) + second_body + (b"\n" if len(second_body) % 2 else b"")
    for mname, body in members:
        out += _ar_header(mname, len(body)) + body + (b"\n" if len(body) % 2 else b"")
    return bytes(out)


def generate_archive(archives: Path | list[Path], output: Path) -> int:
    archive_list = [archives] if isinstance(archives, Path) else list(archives)
    machine, symbols = scan_archives_undefined_seams(archive_list)
    payload = build_coff_guard_archive(symbols, machine)
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.is_file() and output.read_bytes() == payload:
        return len(symbols)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{output.name}.", suffix=".tmp", dir=output.parent)
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(payload)
        os.replace(tmp_name, output)
    except BaseException:
        Path(tmp_name).unlink(missing_ok=True)
        raise
    return len(symbols)


def inspect_pe_leaked_seams(executable: Path) -> list[str]:
    """Return any `.obsdead` guard symbol names that survived `/OPT:REF` into `executable`."""
    data = executable.read_bytes()
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise ValueError(f"{executable}: not a PE image")
    pe_off = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe_off : pe_off + 4] != b"PE\x00\x00":
        raise ValueError(f"{executable}: missing PE signature")
    machine = struct.unpack_from("<H", data, pe_off + 4)[0]
    n_sec = struct.unpack_from("<H", data, pe_off + 6)[0]
    opt_sz = struct.unpack_from("<H", data, pe_off + 20)[0]
    sec_off = pe_off + 24 + opt_sz
    trap = TRAP_OPCODES.get(machine, TRAP_OPCODES[MACHINE_AMD64])

    leaked: list[str] = []
    for i in range(n_sec):
        off = sec_off + i * 40
        name = data[off : off + 8].rstrip(b"\x00").decode("ascii", "replace")
        if name != ".obsdead":
            continue
        vsize = struct.unpack_from("<I", data, off + 8)[0]
        raw_sz = struct.unpack_from("<I", data, off + 16)[0]
        raw_ptr = struct.unpack_from("<I", data, off + 20)[0]
        blob = data[raw_ptr : raw_ptr + min(vsize, raw_sz)]
        pos = 0
        while pos + len(trap) <= len(blob):
            if blob[pos : pos + len(trap)] == trap:
                end = blob.find(b"\x00", pos + len(trap))
                if end > pos + len(trap):
                    leaked.append(blob[pos + len(trap) : end].decode("ascii", "replace"))
                    pos = (end + 4) & ~3
                    continue
            pos += 1
        if not leaked and vsize > 0:
            leaked.append("<unknown .obsdead entry>")
    return sorted(set(leaked))


def verify_executable(executable: Path) -> int:
    leaked = inspect_pe_leaked_seams(executable)
    if not leaked:
        return 0
    # Remove the invalid binary so a subsequent build cannot treat it as up-to-date.
    executable.unlink(missing_ok=True)
    print(
        f"error: {executable.name} has {len(leaked)} live unresolved Rust seam symbol(s) "
        f"(retained in .obsdead after /OPT:REF):",
        file=sys.stderr,
    )
    for sym in leaked:
        print(f"  {sym}", file=sys.stderr)
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    gen = sub.add_parser("generate", help="Generate a COFF .obsdead guard archive from COFF staticlibs")
    gen.add_argument(
        "--archive",
        dest="archives",
        action="append",
        type=Path,
        required=True,
        help="Input COFF .lib archive (may be specified multiple times)",
    )
    gen.add_argument("--output", type=Path, required=True, help="Output guard .lib path")

    ver = sub.add_parser("verify", help="Verify no .obsdead guard symbol survived /OPT:REF in an executable")
    ver.add_argument("executable", type=Path, help="Linked PE executable to inspect")

    args = parser.parse_args(argv)
    if args.command == "generate":
        generate_archive(args.archives, args.output)
        return 0
    return verify_executable(args.executable)


if __name__ == "__main__":
    raise SystemExit(main())
