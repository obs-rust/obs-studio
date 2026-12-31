//! `shared/media-playback/media-playback/media-glue.c.h`: the packet reads
//! of ten seconds of a 60 fps video with its audio (1200 packets, each from
//! the pool and to its decoder), on a media whose steps only count and
//! answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_media_glue::oracle_mp_glue_next_packet;
use obs_media_playback::ffi::media_glue::{MpPacketHost, mp_glue_next_packet};
use obs_media_playback::media_glue::{PacketRead, PacketStreams};

const PACKETS: u32 = 1200;

/// # Safety
///
/// `o` is the step count of the table, used by no one else during the read.
unsafe fn count(o: *mut c_void) -> u32 {
    // SAFETY: the caller's contract.
    unsafe {
        *o.cast::<u32>() += 1;
        *o.cast::<u32>()
    }
}

macro_rules! steps {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = |$n:ident| $value:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) -> $ret {
                $(let _ = $arg;)*
                // SAFETY: the table's opaque is the count.
                let $n = unsafe { count(o) };
                $value
            }
        )*
    };
}

steps! {
    pool_take() -> bool = |_n| true;
    alloc() -> () = |_n| ();
    read() -> i32 = |_n| 0;
    log_read_failed(err: i32) -> () = |_n| ();
    pool_put() -> () = |_n| ();
    streams() -> PacketStreams = |_n| PacketStreams {
        has_audio: true,
        audio_index: 1,
        has_video: true,
        video_index: 0,
    };
    packet() -> PacketRead = |n| PacketRead {
        stream_index: i32::from(n % 2 == 0),
        size: 1000,
    };
    push_audio() -> () = |_n| ();
    push_video() -> () = |_n| ();
}

fn ten_seconds(next: unsafe fn(*const MpPacketHost) -> i32) -> u32 {
    let mut steps = 0_u32;
    let host = MpPacketHost {
        opaque: (&raw mut steps).cast(),
        pool_take,
        alloc,
        read,
        log_read_failed,
        pool_put,
        streams,
        packet,
        push_audio,
        push_video,
    };
    for _ in 0..PACKETS {
        // SAFETY: every pointer is set and `steps` outlives the call.
        unsafe { next(&raw const host) };
    }
    steps
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_media_glue/1200_packet_reads",
        // SAFETY: every pointer of the table is set (ten_seconds()).
        || ten_seconds(|h| unsafe { mp_glue_next_packet(h) }),
        // SAFETY: the oracle's struct mp_packet_host has this layout (the
        // Tier 3 layout test).
        || ten_seconds(|h| unsafe { oracle_mp_glue_next_packet(h.cast()) }),
    );
}
