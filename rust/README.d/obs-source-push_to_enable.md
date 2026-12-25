# `obs-source::push_to_enable`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-push-to-enable.c.h` | `obs-source::push_to_enable` | Push-to-mute/talk enable setters swapped in hybrid libobs (#4385). Preserves NULL diagnostics, audio-mutex ordering, change-only synchronous signals and payloads, independent bits and audio-only logging. Real field adapter, original signal seam, mirrored Tier 1 and original-C differential tests, unchanged actual-library Tier 2. No intentional differences; Tier 4 does not apply. |
