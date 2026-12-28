# `obs-output::output_total_frames`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-output-total-frames.c.h` | `obs-output::output_total_frames` | Atomic total-frame getter through a borrowed C long address; preserves NULL logging, zero default and C int narrowing. Real-header view/scalar layouts, unchanged C characterization and exact differential coverage. No intentional differences. |
