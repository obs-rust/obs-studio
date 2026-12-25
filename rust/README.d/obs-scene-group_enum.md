# `obs-scene::group_enum`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-group-enum.c.h` | `obs-scene::group_enum` | Reuses the Rust group-scene getter and delegates exactly once to the scene enumerator (`obs_scene_enum_items()`, Rust since #6066) for a present scene. Preserves NULL/non-group/absent-scene no-ops and callback/param identity, including NULL. Snapshot, removal, ordering and early stop remain in the existing enumerator. Tier 1 mirrors unchanged test_scene_group_enum; Tier 3 compares the original wrapper and complete private state. No intentional differences. |
