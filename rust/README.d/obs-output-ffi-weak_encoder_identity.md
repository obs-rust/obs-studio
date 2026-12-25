# `obs-output::ffi::weak_encoder_identity`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-weak-encoder-identity.c.h` | `obs-output::ffi::weak_encoder_identity` | Thin export over the shared block `obs-core::control_block` (#7689; see `libobs/obs-context-setup.c.h`). Identity query; NULL names nothing. No intentional differences. |
