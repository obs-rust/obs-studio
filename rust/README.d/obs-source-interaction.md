# `obs-source::interaction`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-interaction.c.h` | `obs-source::interaction` | Five public interaction dispatchers; safe Rust preserves source validation, capability gating, optional callbacks and exact payload forwarding. Private C field adapter only; unchanged C characterization covers hybrid and reference libraries. Tier 3 calls the extracted original C with arbitrary flags, callback masks and scalar arguments; layout checks measure both public event structs and the private adapter against C headers. No intentional behavior differences. |
