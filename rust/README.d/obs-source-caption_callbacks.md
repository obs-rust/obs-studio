# `obs-source::caption_callbacks`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-caption-callbacks.c.h` | `obs-source::caption_callbacks` | Public caption registration swapped in hybrid libobs; ordered duplicates, first exact-pair removal, NULL entries and exact NULL-source diagnostics preserved. The real private adapter retains the source caption mutex and C darray allocation. Tier 1 mirrors the unchanged characterization; Tier 3 compares bounded generated operation sequences and real-header layouts against the original C. | None. |
