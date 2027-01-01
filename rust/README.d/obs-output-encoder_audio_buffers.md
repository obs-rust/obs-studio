# `obs-output::encoder_audio_buffers`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-encoder-audio-buffers.c.h` | `obs-output::encoder_audio_buffers` | All-plane deque/output cleanup, active-plane reset and negotiated initialization. The sample rate, planes, block size and frame sizes go through their owner, `obs-core::ffi::encoder_audio_format` (#7706), whose only writer this is. Private borrowed view keeps the encoder layout in C and allocations on bmalloc/bfree. Negotiation precedes geometry writes and the frame-size callback; callback changes to blocksize and planes remain visible. Unchanged C characterization, safe Tier 1 assertions, real-header layout and original-C differential coverage. No intentional differences. |
