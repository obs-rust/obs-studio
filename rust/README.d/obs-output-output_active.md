# `obs-output::output_active`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-active.c.h` | `obs-output::output_active` | Atomic active query through borrowed C flag addresses. Preserves silent NULL false and short-circuit active/reconnecting loads. Real-header layout, exact differential parity, whole-output immutability and unchanged C characterization cover the port. No intentional differences. |
