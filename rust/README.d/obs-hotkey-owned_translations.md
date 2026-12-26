# `obs-hotkey::owned_translations`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-owned-translations.c.h` | `obs-hotkey::owned_translations` | Six audio and two scene-item descriptions, copied into bmem-owned slots through a real-header field adapter. Preserves release-before-copy order, null versus empty values, replacement, group isolation and existing registration snapshots. Tier 2 uses unchanged public C characterization; Tier 3 compares the original bodies over random byte strings and replacement sequences: the eight strings after each call and, in an isolated child process, the live bmem allocations. No intentional differences. |
