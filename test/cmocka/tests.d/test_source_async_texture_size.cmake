# set_async_texture_size() and its init_gpu_conversion() step (#5951): an
# unbuffered async source fed one frame a tick from a tick callback, the
# fields, the textures' sizes and formats and async_update_texture read on
# the next tick: a plain frame, planar and two-plane frames converted on the
# GPU, an unchanged frame, a format, size or transfer change, deinterlacing
# on, and a texture too wide to make. It makes textures on the video thread,
# so it runs (under xvfb-run) on Linux and skips without a display.
# Canonical target and test: test/cmocka/build/test-graph.json.
