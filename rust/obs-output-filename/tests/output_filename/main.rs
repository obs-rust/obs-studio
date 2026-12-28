//! obs-output-filename tests (#6114): Tier 1 for the recording, replay
//! buffer, screenshot and stream-dump name pipeline. Every case mirrors
//! `test/cmocka/test_output_filename_format.c` and
//! `test/cmocka/test_output_filename_reserve.c` in the same order; the C
//! tests stay unchanged and are the Tier 2 check.

mod fault;
mod format;
mod reserve;
