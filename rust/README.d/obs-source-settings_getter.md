# `obs-source::settings_getter`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-settings-getter.c.h` | `obs-source::settings_getter` | Source settings getter (#4162): stored pointer identity, exactly one added reference, unchanged source/settings and NULL diagnostic. While the deferred `update` callback runs on another thread and a change waits for it, the result is a merged copy instead (`obs-source-settings-overlap.h`, #8143). Rust rejects NULL before the thin private accessor; Tier 1 and original-C Tier 3 with live settings reference counts, unchanged scene Tier 2 tests. No layout mirrored, no protocol changes or intentional differences. |
