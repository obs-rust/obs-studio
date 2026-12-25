//! `plugins/obs-outputs`, #7692: what the outputs do for every AV1 packet
//! (`rtmp-av1.c.h`).

use criterion::Criterion;
use obs_outputs::ffi::obs_outputs_av1_packet;
use obs_util::ffi::bmem::{bfree, bmalloc};

unsafe extern "C" {
    fn oracle_outputs_av1_packet(
        data: *const u8,
        size: usize,
        keyframe: *mut bool,
        priority: *mut i32,
        out: *mut u8,
        capacity: usize,
    ) -> usize;
}

/// A temporal delimiter and a frame OBU of `size` bytes.
fn temporal_unit(size: usize) -> Vec<u8> {
    let mut data = vec![0x12, 0, 0x32];
    let mut rest = size;
    while rest > 0x7f {
        data.push(rest as u8 | 0x80);
        rest >>= 7;
    }
    data.push(rest as u8);
    data.push(0x30); // an inter frame that is shown
    data.resize(data.len() + size - 1, 0x5a);
    data
}

/// `obs_parse_av1_packet()` of the plugin: a reference count and the OBUs.
fn rust_packet(data: &[u8]) -> (usize, bool, i32) {
    let (mut keyframe, mut priority) = (false, 0);
    // SAFETY: the buffer holds the count and as many bytes as the packet has.
    let size = unsafe {
        let buffer = bmalloc(8 + data.len()).cast::<u8>();
        buffer.cast::<i64>().write_unaligned(1);
        let size = obs_outputs_av1_packet(
            data.as_ptr(),
            data.len(),
            &raw mut keyframe,
            &raw mut priority,
            buffer.add(8),
            data.len(),
        );
        bfree(buffer.cast());
        size
    };
    (size, keyframe, priority)
}

/// The original does the same itself. Without a buffer, the oracle's entry
/// point does not copy its result again.
fn original_packet(data: &[u8]) -> (usize, bool, i32) {
    let (mut keyframe, mut priority) = (false, 0);
    // SAFETY: `data` is live, and nothing is written without a buffer.
    let size = unsafe {
        oracle_outputs_av1_packet(
            data.as_ptr(),
            data.len(),
            &raw mut keyframe,
            &raw mut priority,
            std::ptr::null_mut(),
            0,
        )
    };
    (size, keyframe, priority)
}

pub fn benchmarks(criterion: &mut Criterion) {
    for (name, size) in [
        ("outputs/av1_packet_1k", 1_000),
        ("outputs/av1_packet_40k", 40_000),
        ("outputs/av1_packet_400k", 400_000),
    ] {
        let data = temporal_unit(size);
        super::pair(
            criterion,
            name,
            || rust_packet(&data),
            || original_packet(&data),
        );
    }
}
