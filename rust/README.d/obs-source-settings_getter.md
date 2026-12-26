# `obs-source::settings_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-settings-getter.c.h` | `obs-source::settings_getter` | Source settings getter (#4162): stored pointer identity, exactly one added reference, unchanged source/settings and NULL diagnostic. Thin private accessor rejects NULL in Rust first; Tier 1 and original-C Tier 3 with live settings reference counts, unchanged scene Tier 2 tests. No layout mirrored, no protocol changes or intentional differences. |
