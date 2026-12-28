# `obs-output::encoder_roi_state`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-roi-state.c.h` | `obs-output::encoder_roi_state` | Swapped in hybrid `libobs` (group `libobs.ported-encoder-roi-state`). `obs_encoder_has_roi` and `obs_encoder_get_roi_increment` preserve NULL defaults and exact debug diagnostics, full-width count/increment reads and the original lack of locking. A private field-pointer seam borrows addresses from the real encoder without mirroring its layout; real-header tests check the view size, alignment and every offset. The unchanged actual-library `test_encoder_roi_state_getters` checks both libraries, independent state and no mutation. Tier 1 and Tier 3 cover NULL logging and edge/full-range randomized values, with proptest persistence disabled and mutation sensitivity checked. No intended behavior differences; no Tier 4 surface. |
