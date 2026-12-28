# `obs-encoder::ffi::refcounts`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-refcounts.c.h` | `obs-encoder::ffi::refcounts` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_encoder_release()`, `obs_encoder_get_ref()` and `obs_weak_encoder_get_encoder()`. No shutdown check. Tier 3 compares the counts, the counts the destroy sees and the untouched encoder. No intentional differences. |
