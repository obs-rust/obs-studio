# `obs-source::properties`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-properties.c.h` | `obs-source::properties` | Source type and instance property constructors (#4349), preserving modern callback precedence, callback arguments, default/current settings application, absent callbacks and NULL results. Private field adapters retain the real C layout. Tier 1 mirrors the characterization; Tier 3 compares the original C with real settings and properties. No intentional differences; Tier 4 is inapplicable. |
