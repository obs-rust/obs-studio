# `obs-encoder::media_getters`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-media-getters.c.h` | `obs-encoder::media_getters` | Video, parent-video and audio getters preserve NULL diagnostics, wrong-type warnings, borrowed media identity and FPS override priority, without active/initialized gates or mutation. The frame rate override is read through its owner, `obs-core::ffi::encoder_fps_override` (#7706). Real private-layout snapshot adapter, header-derived layout checks, Tier 1 characterization mirrors and original-C randomized differential coverage in obs-tests-core; unchanged public C characterization runs against both libraries. No intentional behavior differences. The encoder's media goes through its owner, `obs-core::ffi::encoder_media` (#7706). |
