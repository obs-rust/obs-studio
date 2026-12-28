# `obs-output::output_set_media`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-set-media.c.h` | `obs-output::output_set_media` | Media pointer assignment through a private borrowed-field adapter. Preserves NULL diagnostics, encoded rejection, independent media flags, clearing and unrelated state. Tier 1 mirrors the C characterization; Tier 3 checks real-header layout, exact logs and whole-object parity. No intentional differences; Tier 4 inapplicable. |
