"""cargo-nextest for the selected Rust tests, through soldr's managed-tool fetch (#7251).

soldr pins cargo-nextest (`CARGO_NEXTEST_PINNED_VERSION` in soldr's
`known_tools.rs`) and resolves it by sha256 from the soldr-toolchain catalogue,
which serves the same bytes on all eight soldr hosts. This file only chooses
that path; nothing here downloads.

- `SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS=1`: always the pinned, verified binary,
  never a `cargo-nextest` that happens to be on PATH (soldr#816).
- `SOLDR_RESOLVER_ORDER=embed,live`: the embedded and live catalogue only. The
  unpinned GitHub Releases API hop is off, so a catalogue miss fails loudly
  instead of reaching nextest-rs (`ci/test_upstream_tool_downloads.py`).

A newer nextest is a soldr-toolchain `managed-rust-tools.json` entry plus a
soldr pin bump, never a URL here. Linux runs nextest; other hosts keep Cargo's
own runner, as before.
"""
from __future__ import annotations

import host_platform as host

MANAGED_ENV = {
    'SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS': '1',
    'SOLDR_RESOLVER_ORDER': 'embed,live',
}


def managed_nextest_env() -> dict[str, str] | None:
    """The environment for `soldr cargo nextest`, or None where Cargo's runner stays."""
    if not host.is_linux():
        return None
    return dict(MANAGED_ENV)
