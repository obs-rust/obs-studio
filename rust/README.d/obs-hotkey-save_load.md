# `obs-hotkey::save_load`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-hotkey-save-load.c.h` | `obs-hotkey::save_load` | Swapped in hybrid `libobs` (group `libobs.ported-hotkey-save-load`). The 13 public functions that load and save a hotkey's bindings, for one hotkey, a pair and an encoder, output, service or source, and the volume key rule of a scene collection. The registry stays C, behind the private seam `obs-hotkey-seam.h`. Tier 2: `test_hotkey_context_data`, `test_hotkey_bindings_codec`, `test_hotkey_volume_keys`. Tier 3: `save_load_parity`, over a fake registry, compares the call log, the bindings left and the saved JSON. |
