# `obs-encoder::video_tex_active`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-video-tex-active.c.h` | `obs-encoder::video_tex_active` | Texture-input activity preserves one C mutex-protected mix lookup before the absent-mix guard and only the requested NV12/P010 flag read. Opaque C-owned adapters retain private layouts; safe mirrors, unchanged C characterization, real-walk original-C differential and all Rust-static links cover the swap. No behavior change; Tier 4 inapplicable. The encoder's media goes through its owner, `obs-core::ffi::encoder_media` (#7706). |
