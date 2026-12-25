# `obs-scene::item_id`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-item-id.c.h` | `obs-scene::item_id` | Scene item ID getter: exact signed 64-bit C parity, including zero and the original debug diagnostic for null. Leaves every item byte unchanged, with no intended behavior differences. Real-header prefix layout, differential ID/state and unchanged actual-library characterization coverage. |
