# `obs-source::source_name`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-get-name.c.h` | `obs-source::source_name` | Borrowed source context name getter (#4505): unchanged NULL debug diagnostic, private nameless NULL, pointer identity and original lifetime. Lazy safe core, opaque C field adapter and real standalone link support; Tier 1 getter assertions, original-C differential and mutation checks, unchanged context-name Tier 2. No intentional differences; Tier 4 does not apply. |
