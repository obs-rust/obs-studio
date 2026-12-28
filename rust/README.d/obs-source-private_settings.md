# `obs-source::private_settings`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-private-settings.c.h` | `obs-source::private_settings` | Swapped in hybrid `libobs` (group `libobs.ported-source-private-settings`). Source private-settings getter (#4794): the stored `private_settings` pointer's identity with exactly one added reference per call, a stored NULL returned with no diagnostic, the source and its ordinary settings unchanged, and the NULL source's `LOG_DEBUG` line. The live group `libobs.source-private-settings` now holds only the one-read field adapter `obs-source-private-settings-fields.c.h`; the Rust shim rejects NULL before calling it. `test_source_private_settings` sees the swap through the real libobs; Tier 1 mirrors its cases; Tier 3 runs the unchanged C and the Rust ABI over the real private source layout with live data reference counts (fixed cases and a proptest) and compares the NULL diagnostic. No layout mirrored, no intentional differences. |
