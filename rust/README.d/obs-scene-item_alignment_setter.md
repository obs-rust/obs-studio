# `obs-scene::item_alignment_setter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-alignment-setter.c.h` | `obs-scene::item_alignment_setter` | Swapped in hybrid `libobs`. Safe Rust stores every alignment bit between the existing C-owned captured-parent fields lock/unlock, then unconditionally calls the C-owned bounds transform update. NULL is silent; unchanged values still update. Tier 1 mirrors the characterization, unchanged Tier 2 covers live dispatch and callbacks, and Tier 3 compares original C whole-item bytes, alignment at update, call counts and mutex state for arbitrary bits and defer counts. No intentional differences; no network protocol (Tier 4 inapplicable). |
