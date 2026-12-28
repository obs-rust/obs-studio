# `obs-encoder::last_error`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-error-ownership.c.h` | `obs-encoder::last_error` | Setter and private owned duplicate; NULL setter diagnostic, NULL versus empty messages, bmem allocation/free order, independent byte copies and last-error mutex serialization. Original C stays unchanged in its reference-only unity group. Safe core and original-C differential ownership/locking coverage; unchanged C characterization exercises the public setter (its private duplicate remains C-source-only). No intentional differences; duplicate requires a non-NULL encoder. |
