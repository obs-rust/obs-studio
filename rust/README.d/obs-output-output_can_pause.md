# `obs-output::output_can_pause`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output.c.h` | `obs-output::output_can_pause` | `obs_output_can_pause` is swapped in hybrid libobs (original C extracted verbatim into `obs-output-can-pause.c.h`, group `libobs.ported-output-can-pause`). Reads current `info.flags` through a private borrowed field-pointer seam; Rust owns the capability bit and NULL false/debug-log behavior. No locks, references, plugin callbacks or intended behavior differences. Unchanged actual-library `test_output_can_pause` covers individual/full-width flags, NULL diagnostics and unchanged state against both libraries. Tier 1 mirrors it; Tier 3 checks the real-header flag type/value, adapter address, whole-output immutability, exact isolated logging and arbitrary u32 flags. No public struct mirror or protocol surface. |
