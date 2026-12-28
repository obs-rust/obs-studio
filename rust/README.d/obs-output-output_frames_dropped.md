# `obs-output::output_frames_dropped`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-frames-dropped.c.h` | `obs-output::output_frames_dropped` | Dropped-frame callback getter through a real private-layout adapter. Preserves NULL diagnostics, missing-callback zero, exact signed result, context identity and one invocation. Existing C characterization, real-header layout, whole-output immutability and differential coverage; no intentional differences. |
