# `obs-scene::refs`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-scene-ref.c.h` | `obs-scene::refs` | Scene ownership delegates to the existing source API without a separate counter. Preserves NULL no-ops, argument scene identity on successful promotion, one source retain/release and expiry. Tier 1 mirrors unchanged `test_scene_ref`; Tier 3 uses original scene/source C bodies and real private layouts. No intentional differences. |
