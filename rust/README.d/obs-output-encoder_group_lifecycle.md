# `obs-output::encoder_group_lifecycle`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-group-lifecycle.c.h` | `obs-output::encoder_group_lifecycle` | Encoder-group allocation, deferred destruction and ordered locked teardown swapped in hybrid libobs. The group's lock and members go through their one owner, `obs-core::ffi::encoder_group` (#7706), whose guard is the group's mutex. Native allocation, the group's state and the mutex's creation and destruction stay behind C adapters; the safe core clears each encoder back-pointer before releasing its reference, frees the list, unlocks and destroys the mutex, then frees the group. Tier 1 mirrors the source characterization; real-header view layout and bounded randomized C/Rust operation traces include init failure and the locked stop-path handoff. Actual-library Tier 2 checks zero initialization, deferred requests, back-pointers and strong-reference ownership. No intentional differences; Tier 4 is inapplicable. |
