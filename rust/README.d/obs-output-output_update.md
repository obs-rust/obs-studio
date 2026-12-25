# `obs-output::output_update`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-update.c.h` | `obs-output::output_update` | Swapped in hybrid `libobs` (group `libobs.ported-output-update`). `obs_output_update()` merges the incoming settings into the stored ones through `obs_data_apply()`, then calls the type's `update` with the plugin data and the stored settings when it has one; a NULL output logs and does nothing else. The live adapter `obs-output-update-fields.c.h` gives the stored settings, whether the type has an update, and the call. No lock, as in C, and nothing of the output is held across the plugin's callback. Tier 1 mirrors of the unchanged Tier 2 characterization and original-C differential coverage of the merged settings and the callback. No intentional differences; Tier 4 does not apply. |
