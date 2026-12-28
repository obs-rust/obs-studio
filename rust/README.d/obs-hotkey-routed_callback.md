# `obs-hotkey::routed_callback`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-routed-callback.c.h` | `obs-hotkey::routed_callback` | Synchronous direct dispatch under the existing recursive registry mutex, preserving disabled routing, missing core and unknown-ID no-ops. Thin ABI bridge reuses the registry seam and keeps private C layouts opaque. Tier 2: unchanged `test_hotkey_pair_latch`; Tier 3: original extracted C, argument and pointer identity, recursive callback traces and held-lock order. |
