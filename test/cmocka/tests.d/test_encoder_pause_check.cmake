# Characterization of pause_reset(), video_pause_check() and
# audio_pause_check() of libobs/obs-encoder-pause-check.c.h before their port
# to rust/obs-output (encoder_pause_check, #6670), on a stand-alone pause
# record and audio buffer: no pause, a frame before, at, inside and at the end
# of a pause, an audio buffer passed, cut at the pause start, dropped whole
# and cut at the pause end (each plane advanced up to the first NULL one), the
# offset taken off every buffer, the truncating conversions and the reset,
# with each call taking the record's mutex once (pthread_mutex_lock/unlock are
# renamed to the test's recorders). The functions are hidden in libobs, so
# test_encoder_pause_check builds the C source (with the C decisions of
# obs-encoder-pause.c.h) on its own; no display and no libobs core. Its twin
# test_encoder_pause_check_rust builds the same file against
# libobs_rust-static with the real private adapters
# (encoder-pause-check-record-support.c), so the same assertions run on the
# Rust shims.
# test_output_pause, test_raw_output_resume_audio and
# test_replay_buffer_pause_stop cover the callers through the real libobs.
# Target and test are declared in ../build/test-graph.d.
