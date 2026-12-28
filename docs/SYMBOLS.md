# Debug symbols

This page is for clients, crash reporters, and their agents who need to turn
addresses in an OBS-Studio-Rust crash report into `file:line` frames. It
describes the published Windows symbol archives and how to verify them, and
proposes a machine-readable index and symbol-server URL layout.

## What is published

Every tagged stable and beta release (`obs-studio-rust-v*`) attaches one
symbol archive per Windows architecture next to the normal packages:

| Release tag | Asset |
|---|---|
| `obs-studio-rust-v1.1.2` | `OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip` |
| `obs-studio-rust-v1.1.2` | `OBS-Studio-Rust-1.1.2-windows-arm64-symbols.zip` |

The asset name follows:

```text
OBS-Studio-Rust-<version>-windows-<arch>-symbols.zip
```

where `<version>` is the release version without the tag prefix (`1.1.2`) and
`<arch>` is `x64` or `arm64`. The download URL is:

```text
https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v<version>/OBS-Studio-Rust-<version>-windows-<arch>-symbols.zip
```

Examples:

```text
https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip
https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/OBS-Studio-Rust-1.1.2-windows-arm64-symbols.zip
```

Symbol archives exist for the tagged releases `v1.1.0-beta.20261220`,
`v1.1.1-beta.20261221`, `v1.1.1-beta.20261223`, `v1.1.1`, and `v1.1.2`.
This includes both dated beta/nightly tags and stable releases. The separate,
rolling `continuous` pre-release does **not** publish symbols yet, so crash
reports from a `continuous` build cannot currently be symbolized from
published assets.

### What is inside

The archive mirrors the installed Windows application tree. PDBs live under
`bin/64bit/`, named after their module:

```text
bin/64bit/obs64.pdb
bin/64bit/obs.pdb
bin/64bit/libobs-d3d11.pdb
bin/64bit/obs-frontend-api.pdb
...
```

The archive is the full set of PDBs for that build (for 1.1.2 x64: 89 MiB
compressed, 353 MiB uncompressed, 56 files). The largest files are
`obs64.pdb` (52.0 MiB), `obs.pdb` (9.8 MiB), and `libobs-d3d11.pdb`
(5.7 MiB); the four core modules (`obs64`, `obs`, `libobs-d3d11`,
`obs-frontend-api`) account for about 68 MiB uncompressed.

Windows PE targets are linked with
`/PDBALTPATH:$<TARGET_PDB_FILE_NAME:...>` (see
`cmake/windows/helpers.cmake`), so the CodeView record in each shipped binary
stores only the bare PDB file name. That is what allows WinDbg, Visual Studio,
and symbol servers to resolve the PDB by CodeView GUID and age without a
custom path.

## Verify before use

Every release asset is listed in the release's `SHA256SUMS` file. Download
the archive and `SHA256SUMS`, then check the exact archive before extracting
anything:

```bash
set -euo pipefail
curl -fLO https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip
curl -fLO https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/SHA256SUMS
grep -F '  OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip' SHA256SUMS | sha256sum -c -
```

## Recipe: symbolize a release crash dump

This is the copy-paste workflow for a crash from the 1.1.2 x64 release. It
works on a machine with no local PDBs. On Windows, use `curl`, `certutil`, or
PowerShell equivalents in place of the shell steps.

```bash
set -euo pipefail
# 1. identity: which build produced the crashing binary?  (never trust "1.1.2 BETA" alone)
#    -> tag + arch, or the CodeView GUID from the crashing DLL
# 2. symbols
curl -fLO https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip
curl -fLO https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/SHA256SUMS
grep -F '  OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip' SHA256SUMS | sha256sum -c -
# 3. only the modules named in the crash
unzip -j OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip 'bin/64bit/libobs-d3d11.pdb' 'bin/64bit/obs.pdb' -d pdb
# 4. RVA = frame address - module base (both printed in the report's module table), then resolve
llvm-pdbutil dump --section-headers pdb/libobs-d3d11.pdb
llvm-pdbutil dump -l pdb/libobs-d3d11.pdb          # subtract the section VA before comparing
```

Worked example: `libobs-d3d11.dll!0x7FF8886401DD` with module base
`0x7FF888630000` gives RVA `0x101DD`, which resolves to
`d3d11-subsystem.cpp.hpp:2961` (`gs_texture_unmap`), with the caller frames in
`device_probe::HasBadNV12Output` — the crash happened during D3D11 device
creation inside the NV12 probe.

## Machine-readable index (proposed)

**Proposed, not yet published.** Tagged releases would publish a small
`symbols.json` asset, generated from the PDBs and the PE debug directories, so
a tool could map a crashed module to its PDB without downloading the full
archive. The proposed schema is:

```json
{
  "schema": 1,
  "release": "1.1.2",
  "target": "windows-x64",
  "modules": [
    {
      "name": "libobs-d3d11.dll",
      "ts": "6938A41C",
      "size_of_image": "00035000",
      "guid": "8A5C...3F",
      "age": 1,
      "file": "bin/64bit/libobs-d3d11.pdb",
      "size": 5992448,
      "sha256": "...",
      "asset": "OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip"
    }
  ],
  "archive": {
    "name": "OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip",
    "url": "https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.1.2/OBS-Studio-Rust-1.1.2-windows-x64-symbols.zip",
    "sha256": "..."
  }
}
```

The same `symbols` block is proposed to be mirrored in the release's
`manifest.json` (the current manifest does not contain one yet), so updaters
and agents that already fetch the manifest would get the index for free. To
identify a module, a tool would match its name and `ts` (PE `TimeDateStamp`)
and `size_of_image`; the CodeView `guid` and `age` match the PDB lookup key. A
query such as "do you have symbols for `8A5C...3F:1`?" would be answered by
scanning `modules` for that `guid` and `age`.

## Symbol server URL layout (proposed)

**Proposed, not yet published.** The symbol-server tree would be static and
hosted on GitHub Pages:

```text
https://obs-rust.github.io/obs-studio-symbols/pdb/<name>.pdb/<GUID><age>/<name>.pdb   # PE (SymStore)
https://obs-rust.github.io/obs-studio-symbols/elf/<build-id>/debug              # ELF/DWARF
https://obs-rust.github.io/obs-studio-symbols/macho/<uuid>/<name>.dSYM/...      # Mach-O
```

Because the CodeView record in our Windows binaries is a bare file name,
WinDbg and Visual Studio would resolve PDBs by GUID with no custom code:

```text
set _NT_SYMBOL_PATH=srv*C:\symcache*https://obs-rust.github.io/obs-studio-symbols/pdb
```

That one line would turn a client-supplied dump into a symbolized stack on a
developer's machine; Linux and macOS would use the same tree via build-id and
UUID.

Symbols on the rolling `continuous` channel, per-module assets, the
`symbols.json` index, and the Pages tree are proposed follow-ups tracked on
issue #8006; the release archive, `SHA256SUMS`, and this recipe are the stable
interface to rely on today.
