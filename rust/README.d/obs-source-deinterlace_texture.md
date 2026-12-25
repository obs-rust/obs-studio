# `obs-source::deinterlace_texture`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-source-deinterlace-texture.c.h` | `obs-source::deinterlace_texture` | Safe previous-frame allocation sequence with a thin FFI bridge and real-header field adapter, which hands Rust the field addresses: each field is read where the C reads it (the channel count before every plane, each plane after the allocations before it, the async size only on the CPU path). Preserves SDR/HDR format selection, render-before-planes order, one mip, NULL data, GS_DYNAMIC, unused destinations, and independent allocation failures. Tier 1 mirrors the direct C characterization; Tier 3 compares original C and Rust on real source objects, records every graphics argument and destination, also with allocations that change the channel count and the next plane, and probes all bridge offsets. Channel counts above MAX_AV_PLANES are excluded as C out-of-bounds access. No protocol surface (Tier 4). |
