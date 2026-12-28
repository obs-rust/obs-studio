# `obs-hotkey::enumeration`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-enum.c.h` | `obs-hotkey::enumeration` | Public hotkey/binding enumeration and the private context seam. Preserves the recursive lock, cached next hash entry before callbacks, binding array snapshot, context ID snapshot with live lookups, missing-ID skips and early termination. Private layouts stay in C field adapters. Tier 1 mirrors `test_hotkey_enum`, Tier 2 runs it unchanged against both libraries, and Tier 3 compares the original C with recursive callbacks, current-node removal and context replacement. NULL contexts are a Rust no-op extension; invalid callbacks remain outside the C contract. |
