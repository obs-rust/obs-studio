# `obs-output::ffi::output_strong_ref`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-strong-ref.c.h` | `obs-output::ffi::output_strong_ref` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). `obs_output_release()` and `obs_output_get_ref()` (#6216). No shutdown check. Tier 3 compares the counts, the counts the destroy sees and the untouched output, and rejects three planted mutants. No intentional differences. |
