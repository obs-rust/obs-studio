# `obs-source::deinterlace_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-deinterlace-getters.c.h` | `obs-source::deinterlace_getters` | Read-only mode and field-order getters, with the original NULL defaults and setter-named debug diagnostics. Rust reads only the requested borrowed field through a private C pointer view, not a mirror of `obs_source`. No intentional differences. Actual-library unchanged C characterization runs against hybrid and C reference; real-header view/enum layout checks and differential tests cover all mode bits, independent field order, NULL logging and unchanged source bytes. |
