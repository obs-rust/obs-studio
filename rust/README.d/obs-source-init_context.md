# `obs-source::init_context`, `obs-source-seam::ffi::source_init_context`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-init-context.c.h` | `obs-source::init_context`, `obs-source-seam::ffi::source_init_context` | No intentional differences. Initializes context before registering all 40 signals; failures propagate without cleanup. Tier 1 mirrors the unchanged C characterization, Tier 3 compares against the original C with controlled dependencies. |
