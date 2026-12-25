# `obs-output::encoder_init`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-init.c.h` | `obs-output::encoder_init` | Encoder context/mutex initialization swapped through a private C operation table. Rust preserves sentinel setup, immediate failure returns, partial state, recursive lock selection and live defaults callback order. Original C body retained unchanged for the reference and differential oracle; real-header table layout and unchanged public creation characterization cover the boundary. No intentional differences; Tier 4 does not apply. |
