# `obs-core::base_effect`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-base-effect.c.h` | `obs-core::base_effect` | Borrowed video effects: all ten enum mappings, null stored effects and unknown IDs. Lazy safe selection and private field adapters preserve pointer identity and video ownership without exposing the core layout. Tier 1 mirrors unchanged `test_base_effect`; Tier 3 compares the original C switch with null, distinct, aliased and random pointer fields and verifies unchanged storage. Tier 4 does not apply. |
