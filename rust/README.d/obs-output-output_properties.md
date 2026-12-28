# `obs-output::output_properties`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-properties.c.h` | `obs-output::output_properties` | Output defaults and type/instance properties (#4300), through opaque callback/context snapshots. Preserves NULL type callback data, instance settings application, temporary defaults release and optional callbacks. Tier 1 mirrors C characterization; Tier 3 compares callback/settings traces and allocation balance. |
