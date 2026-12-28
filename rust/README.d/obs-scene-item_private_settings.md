# `obs-scene::item_private_settings`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-sceneitem-private-settings.c.h` | `obs-scene::item_private_settings` | Swapped in hybrid `libobs` (group `libobs.ported-scene-item-private-settings`). Returns the item's stored `private_settings` unchanged, stored NULL included, after exactly one `obs_data_addref` per call; a NULL item logs the original `obs_ptr_valid` LOG_DEBUG diagnostic and returns NULL. The shim reads only that field, unlocked as in C, through a real-header-verified item prefix; no new private adapter. Unchanged actual-library C characterization (`test_sceneitem_private_settings`) covers Tier 2; Tier 3 compares identity, reference counts, every item byte and the NULL log with the unchanged extracted C. No intentional differences; Tier 4 does not apply. |
