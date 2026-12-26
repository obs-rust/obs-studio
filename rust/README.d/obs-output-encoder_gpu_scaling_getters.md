# `obs-output::encoder_gpu_scaling_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-gpu-scaling-getters.c.h` | `obs-output::encoder_gpu_scaling_getters` | Public `obs_encoder_gpu_scaling_enabled` and `obs_encoder_get_scale_type`, through borrowed private field addresses. Preserves NULL debug diagnostics, non-video warnings with the encoder name, and the stored GPU scale type independently of CPU scaled dimensions. Tier 1 mirrors the actual-library characterization; Tier 3 checks real-header layout, randomized values, logs and whole-encoder immutability. Unchanged Tier 2 exercises both libraries. No intentional differences. |
