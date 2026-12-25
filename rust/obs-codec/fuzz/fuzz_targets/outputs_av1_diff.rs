//! cargo-fuzz differential target: the AV1 configuration record and packet rewriting
//! of `rust/obs-outputs` against the original C of `plugins/obs-outputs`
//! (`obs-c-oracle`). Any difference in a result or an output byte aborts.
//!
//! Input: OBUs. `codec_oracle` documents the excluded inputs. Seeds:
//! `rust/obs-outputs/tests/outputs/streams`.
//!
//! Run: `soldr cargo +nightly fuzz run outputs_av1_diff` from `rust/obs-codec`.
#![no_main]

#[allow(dead_code)] // each target uses its codec's half
#[path = "../../../obs-outputs/tests/outputs/codec_oracle.rs"]
mod codec_oracle;
#[allow(dead_code)]
#[path = "../../../obs-outputs/tests/outputs/collect.rs"]
mod collect;

use libfuzzer_sys::fuzz_target;
use obs_c_oracle as _; // links the original C
use obs_util as _; // links the allocator used by the C oracle

fuzz_target!(|data: &[u8]| {
    codec_oracle::av1_header_matches(data);
    codec_oracle::av1_packet_matches(data);
});
