# `obs-scene::transform_states`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-transform-states.c.h` | `obs-scene::transform_states` | Scene transform snapshots and restore, selected/all items, depth-first group records, UUID and parent/name resolution, normalized bounds, deferred updates and balanced lookup references. The thin bridge uses existing public scene/data APIs without private adapters. Safe mirrors of `test_scene_transform_states`, unchanged Tier 2 scene tests, public struct layout checks and generated differential cases execute the extracted C oracle. Preserves the characterized nested-group restore limitation. |
