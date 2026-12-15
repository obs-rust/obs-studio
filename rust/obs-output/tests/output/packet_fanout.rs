//! Shared refcounted encoder packet fan-out tests (#6573).
//!
//! Covers:
//! - Safe core (`obs_output::packet_fanout::FanoutSlot`) state machine and
//!   `obs_output::encoder_send_off_packet::send_off` fan-out lifecycle hooks.
//! - Real Rust FFI integration (`with_fanout_scope` + `interleave_packets` +
//!   `process_delay` + `obs_encoder_packet_ref` / `obs_encoder_packet_release`)
//!   measuring exact `bnum_allocs()` deltas in isolated child processes:
//!   - N=4 simultaneous outputs (3 interleaved + 1 delayed) share 1 refcounted
//!     payload allocation instead of N copies, while isolating per-output
//!     `track_idx` and DTS/PTS timestamp offsets.
//!   - Copy-on-write caption mutation on one output allocates a private
//!     caption-bearing buffer and releases its shared ref without corrupting
//!     sibling outputs.
//!   - First-keyframe SEI prepend (`send_first_video_packet`) stays isolated
//!     from the shared raw payload and never aliases or underflows.
//!   - Mixed release order and async retention (`obs_encoder_packet_ref`)
//!     past sibling teardown leave zero UAF and zero `bnum_allocs()` leaks.
//!   - Single-output, zero-consumer, nested re-entrant, and NULL-data edge
//!     cases.

use core::ffi::{c_long, c_void};
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{AtomicI32, AtomicI64, Ordering};

use obs_output::encoder_send_off_packet::{SendOff, send_off};
use obs_output::ffi::output_delay::{encoder_packet, encoder_packet_time, process_delay_at};
use obs_output::ffi::output_interleave::{
    OBS_ENCODER_VIDEO, free_packets, interleave_packets_with_clock,
};
use obs_output::ffi::packet_fanout::{acquire_packet, with_fanout_scope};
use obs_output::packet_fanout::FanoutSlot;
use obs_util::ffi::bmem::bmalloc;

use super::delay_parity::{Fixture as DelayFixture, live, obs_encoder_packet_release};
use super::interleave_parity::{Fixture as InterleaveFixture, Setup};
use super::isolated;

unsafe extern "C" {
    fn obs_encoder_packet_ref(dst: *mut encoder_packet, src: *mut encoder_packet);
}

fn fixed_clock() -> u64 {
    1_000_000_000
}

/// Reads the native `long` reference count sitting right before an owned
/// packet payload (`((long *)data) - 1`).
///
/// # Safety
/// `data` points to an owned payload allocated by
/// `obs_encoder_packet_create_instance` (or the identical refcounted layout).
unsafe fn refcount(data: *const u8) -> i64 {
    assert!(!data.is_null(), "owned payload data must be non-null");
    // SAFETY: owned payload is preceded by one native `long` refcount.
    let p_refs = unsafe { data.cast::<c_long>().sub(1) };
    if size_of::<c_long>() == size_of::<i64>() {
        // SAFETY: aligned atomic `long` of 8 bytes.
        unsafe { AtomicI64::from_ptr(p_refs.cast_mut().cast()) }.load(Ordering::SeqCst)
    } else {
        // SAFETY: aligned atomic `long` of 4 bytes.
        i64::from(unsafe { AtomicI32::from_ptr(p_refs.cast_mut().cast()) }.load(Ordering::SeqCst))
    }
}

/// Simulates `add_caption()` in `libobs/obs-output.c.h`: allocates a brand-new
/// refcounted buffer (`[long ref=1][original bytes][suffix]`), releases the
/// old shared packet handle via `obs_encoder_packet_release()`, and updates
/// `pkt` to point to the new caption-bearing payload.
///
/// # Safety
/// `pkt` holds an owned refcounted packet with `pkt.size` readable bytes.
unsafe fn cow_append_caption(pkt: &mut encoder_packet, suffix: &[u8]) {
    let backup = *pkt;
    let total = size_of::<c_long>() + pkt.size + suffix.len();
    // SAFETY: bmalloc returns a `long`-aligned block of `total` bytes.
    let block = unsafe { bmalloc(total) }.cast::<u8>();
    // SAFETY: block starts with a `long` refcount = 1.
    unsafe { block.cast::<c_long>().write(1) };
    // SAFETY: copy original payload and append caption bytes.
    unsafe {
        let payload = block.add(size_of::<c_long>());
        if pkt.size > 0 {
            ptr::copy_nonoverlapping(pkt.data, payload, pkt.size);
        }
        ptr::copy_nonoverlapping(suffix.as_ptr(), payload.add(pkt.size), suffix.len());
    }
    // SAFETY: releases only this output's reference to the shared payload.
    unsafe { obs_encoder_packet_release(pkt) };
    *pkt = backup;
    // SAFETY: payload sits one `long` after `block`.
    pkt.data = unsafe { block.add(size_of::<c_long>()) };
    pkt.size = backup.size + suffix.len();
}

fn make_idr_payload(size: usize, seed: u8) -> Vec<u8> {
    let mut buf = vec![0u8; size];
    // Annex-B IDR NAL start code + header, followed by deterministic pattern.
    buf[0] = 0x00;
    buf[1] = 0x00;
    buf[2] = 0x00;
    buf[3] = 0x01;
    buf[4] = 0x65;
    for (i, b) in buf.iter_mut().enumerate().skip(5) {
        *b = seed.wrapping_add((i % 251) as u8);
    }
    buf
}

fn video_packet(data: &mut [u8], pts: i64, encoder: *mut c_void) -> encoder_packet {
    encoder_packet {
        data: data.as_mut_ptr(),
        size: data.len(),
        pts,
        dts: pts,
        timebase_num: 1,
        timebase_den: 60,
        r#type: OBS_ENCODER_VIDEO,
        keyframe: true,
        dts_usec: pts * 16_666,
        sys_dts_usec: pts * 16_666,
        priority: 0,
        drop_priority: 0,
        track_idx: 0,
        encoder,
    }
}

// ---------------------------------------------------------------------------
// Tier 1: safe core state machine & send_off lifecycle hooks
// ---------------------------------------------------------------------------

#[test]
fn safe_core_fanout_slot_shares_lazily_and_isolates_mismatches() {
    let mut slot = FanoutSlot::<u32>::begin(0x1000, 128 * 1024, 3);
    assert!(slot.is_active());
    assert!(slot.matches(0x1000, 128 * 1024));
    assert!(!slot.matches(0x2000, 128 * 1024));
    assert!(!slot.matches(0x1000, 64 * 1024));

    let mut creates = 0usize;
    let mut shares = 0usize;

    // 1st matching consumer triggers one create + one share.
    let h1 = slot.acquire(
        0x1000,
        128 * 1024,
        || {
            creates += 1;
            42
        },
        |p| {
            shares += 1;
            p
        },
    );
    // 2nd & 3rd matching consumers share without creating.
    let h2 = slot.acquire(
        0x1000,
        128 * 1024,
        || {
            creates += 1;
            99
        },
        |p| {
            shares += 1;
            p
        },
    );
    let h3 = slot.acquire(
        0x1000,
        128 * 1024,
        || {
            creates += 1;
            100
        },
        |p| {
            shares += 1;
            p
        },
    );
    // Mismatched SEI buffer bypasses sharing and allocates independently.
    let h_sei = slot.acquire(
        0x9999,
        128 * 1024 + 32,
        || {
            creates += 1;
            777
        },
        |p| {
            shares += 1;
            p
        },
    );

    assert_eq!((h1, h2, h3, h_sei), (42, 42, 42, 777));
    assert_eq!(creates, 2, "one shared creation + one independent SEI copy");
    assert_eq!(shares, 3, "one share per matching consumer");
    assert_eq!(slot.finish(), Some(42));
    assert!(!slot.is_active());
    assert_eq!(slot.finish(), None);
}

#[test]
fn safe_core_fanout_slot_inactive_for_single_callback_or_null() {
    assert!(!FanoutSlot::<u32>::begin(0x1000, 64, 0).is_active());
    assert!(!FanoutSlot::<u32>::begin(0x1000, 64, 1).is_active());
    assert!(!FanoutSlot::<u32>::begin(0, 64, 4).is_active());
}

#[test]
fn send_off_safe_core_invokes_fanout_lifecycle_hooks_in_order() {
    #[derive(Default)]
    struct MockSendOff {
        callbacks: usize,
        events: Vec<&'static str>,
        fanout_count: Option<usize>,
    }

    impl SendOff for MockSendOff {
        type Time = encoder_packet_time;
        fn log_encode_error(&mut self) {}
        fn full_stop(&mut self) {}
        fn first_received(&mut self) -> bool {
            true
        }
        fn set_first_received(&mut self) {}
        fn packet_dts(&mut self) -> i64 {
            0
        }
        fn packet_timebase_den(&mut self) -> i32 {
            60
        }
        fn offset_usec(&mut self) -> i64 {
            0
        }
        fn set_offset_usec(&mut self, _: i64) {}
        fn start_ts(&mut self) -> u64 {
            0
        }
        fn set_dts_usec(&mut self, _: i64) {}
        fn set_sys_dts_usec(&mut self, _: i64) {}
        fn lock_pause(&mut self) {}
        fn pause_ts_offset(&mut self) -> u64 {
            0
        }
        fn unlock_pause(&mut self) {}
        fn packet_type(&mut self) -> i32 {
            0 // audio: skips timing search
        }
        fn packet_pts(&mut self) -> i64 {
            0
        }
        fn packet_times(&self) -> &[Self::Time] {
            &[]
        }
        fn take_packet_time(&mut self, _: usize) {}
        fn log_no_packet_time(&mut self, _: i64) {}
        fn lock_callbacks(&mut self) {
            self.events.push("lock_callbacks");
        }
        fn callback_count(&mut self) -> usize {
            self.callbacks
        }
        fn begin_fanout(&mut self, count: usize) {
            self.fanout_count = Some(count);
            self.events.push("begin_fanout");
        }
        fn send(&mut self, _: usize, _: bool) {
            self.events.push("send");
        }
        fn end_fanout(&mut self) {
            self.events.push("end_fanout");
        }
        fn unlock_callbacks(&mut self) {
            self.events.push("unlock_callbacks");
        }
        fn release_fanout(&mut self) {
            self.events.push("release_fanout");
        }
        fn count_encoded_frame(&mut self) {}
    }

    let mut mock = MockSendOff {
        callbacks: 3,
        ..MockSendOff::default()
    };
    send_off(&mut mock, true, true);
    assert_eq!(mock.fanout_count, Some(3));
    assert_eq!(
        mock.events,
        [
            "lock_callbacks",
            "begin_fanout",
            "send",
            "send",
            "send",
            "end_fanout",
            "unlock_callbacks",
            "release_fanout",
        ]
    );
}

// ---------------------------------------------------------------------------
// FFI integration tests (isolated child processes for exact bnum_allocs())
// ---------------------------------------------------------------------------

/// (a) N=4 simultaneous outputs (3 interleaved with distinct track slots and
/// timestamp offsets + 1 delayed output) receiving the same 256 KB encoded
/// packet must perform 1 shared refcounted payload allocation (not 4), share
/// one `data` pointer with refcount == 4, keep per-output metadata isolated,
/// and release cleanly to 0 leaked allocations.
#[test]
fn multi_output_fanout_shares_single_payload_allocation() {
    if !isolated(concat!(
        module_path!(),
        "::multi_output_fanout_shares_single_payload_allocation"
    )) {
        return;
    }

    // 3 interleaved outputs + 1 delayed output sharing the same video encoder.
    let mut out0 = InterleaveFixture::new(Setup::c_test(1, 1));
    let mut out1 = InterleaveFixture::new(Setup::c_test(2, 1));
    let mut out2 = InterleaveFixture::new(Setup::c_test(1, 1));
    let mut out3 = DelayFixture::new();
    out3.active_delay_ns = 10_000_000_000; // 10 s: stays buffered in delay queue

    // Share out0's video encoder across out0 (slot 0), out1 (slot 1, slot 0 empty), out2 (slot 0).
    let shared_encoder = out0.video_encoders[0];
    out1.video_encoders[0] = ptr::null_mut();
    out1.video_encoders[1] = shared_encoder;
    out2.video_encoders[0] = shared_encoder;

    // Pre-start interleaved outputs with distinct per-output video timestamp offsets
    // and no audio beyond video so packets remain queued for inspection.
    out0.set_started_with_offsets(0, 10);
    out1.set_started_with_offsets(1, 50);
    out2.set_started_with_offsets(0, 200);

    // Pre-allocate each output's queue/deque backing storage once so the
    // measured `bnum_allocs()` delta reflects ONLY packet payload allocations!
    let mut warmup = make_idr_payload(64, 0x11);
    let mut wpkt = video_packet(&mut warmup, 1000, shared_encoder);
    // SAFETY: live test fixtures and valid packet.
    unsafe {
        interleave_packets_with_clock(out0.ptr(), &raw mut wpkt, ptr::null_mut(), fixed_clock);
        interleave_packets_with_clock(out1.ptr(), &raw mut wpkt, ptr::null_mut(), fixed_clock);
        interleave_packets_with_clock(out2.ptr(), &raw mut wpkt, ptr::null_mut(), fixed_clock);
        process_delay_at(out3.ptr(), &raw mut wpkt, ptr::null_mut(), 1_000_000_000);
    }

    let mut raw = make_idr_payload(256 * 1024, 0xA5);
    let mut pkt = video_packet(&mut raw, 1001, shared_encoder);

    let allocs_before = live();
    // SAFETY: live fixtures and valid packet for the fan-out scope.
    unsafe {
        with_fanout_scope(&raw const pkt, 4, || {
            // Dispatch newest-first as send_off_encoder_packet() does.
            process_delay_at(out3.ptr(), &raw mut pkt, ptr::null_mut(), 1_000_000_000);
            interleave_packets_with_clock(out2.ptr(), &raw mut pkt, ptr::null_mut(), fixed_clock);
            interleave_packets_with_clock(out1.ptr(), &raw mut pkt, ptr::null_mut(), fixed_clock);
            interleave_packets_with_clock(out0.ptr(), &raw mut pkt, ptr::null_mut(), fixed_clock);
        });
    }
    let allocs_after = live();
    let payload_allocs = allocs_after - allocs_before;

    let p0 = *out0.packets().last().expect("out0 packet");
    let p1 = *out1.packets().last().expect("out1 packet");
    let p2 = *out2.packets().last().expect("out2 packet");
    let p3 = *out3.raw_packets().last().expect("out3 delayed packet");

    // Key assertion: 1 shared refcounted payload allocation instead of 4!
    assert_eq!(
        payload_allocs, 1,
        "4 outputs sharing 1 encoder packet must perform 1 payload allocation, not {payload_allocs}"
    );
    assert_eq!(p0.data, p1.data, "out0 and out1 must share payload data");
    assert_eq!(p0.data, p2.data, "out0 and out2 must share payload data");
    assert_eq!(p0.data, p3.data, "out0 and out3 must share payload data");
    assert_ne!(
        p0.data,
        raw.as_mut_ptr(),
        "shared payload must be owned copy"
    );
    // SAFETY: p0.data is an owned refcounted payload.
    assert_eq!(
        unsafe { refcount(p0.data) },
        4,
        "refcount must equal 4 live outputs"
    );

    // Per-output metadata (track_idx, pts/dts offsets) must be fully isolated!
    assert_eq!(p0.track_idx, 0);
    assert_eq!(p0.pts, 1001 - 10);
    assert_eq!(p1.track_idx, 1);
    assert_eq!(p1.pts, 1001 - 50);
    assert_eq!(p2.track_idx, 0);
    assert_eq!(p2.pts, 1001 - 200);
    assert_eq!(p3.pts, 1001);

    // Payload bytes intact even after raw encoder buffer is overwritten.
    let expected = raw.clone();
    raw.fill(0x00);
    // SAFETY: p0.data is valid for expected.len() bytes.
    let got = unsafe { core::slice::from_raw_parts(p0.data, p0.size) };
    assert_eq!(got, expected.as_slice());

    // Teardown in mixed order and confirm zero leaked allocations.
    let before_drop_baseline = live();
    // SAFETY: live fixtures.
    unsafe {
        free_packets(out1.ptr());
        assert_eq!(refcount(p0.data), 3);
        free_packets(out0.ptr());
        assert_eq!(refcount(p2.data), 2);
        free_packets(out2.ptr());
        assert_eq!(refcount(p3.data), 1);
    }
    drop(out3);
    // Dropping out3 releases the last reference to both the warmup and shared packet
    // plus out3's deque buffer; ensure live count decreased strictly and no leaks remain.
    assert!(live() < before_drop_baseline);
    drop(out2);
    drop(out1);
    drop(out0);
    // Confirm the shared 256 KB packet is gone (zero allocs held by our fixtures).
    assert_eq!(
        live(),
        0,
        "all bmem allocations must return to 0 after teardown"
    );
}

/// (b) Copy-on-write caption mutation on one output must NOT corrupt sibling
/// outputs sharing the same refcounted payload.
#[test]
fn caption_cow_mutation_isolates_sibling_outputs() {
    if !isolated(concat!(
        module_path!(),
        "::caption_cow_mutation_isolates_sibling_outputs"
    )) {
        return;
    }

    let mut raw = make_idr_payload(128 * 1024, 0x3C);
    let expected = raw.clone();
    let src = video_packet(&mut raw, 42, ptr::null_mut());

    let allocs_before = live();
    let (mut o0, mut o1, mut o2) = {
        // SAFETY: valid packet for the fan-out scope.
        unsafe {
            with_fanout_scope(&raw const src, 3, || {
                let a = acquire_packet(&src);
                let b = acquire_packet(&src);
                let c = acquire_packet(&src);
                (a, b, c)
            })
        }
    };
    assert_eq!(live() - allocs_before, 1, "3 outputs share 1 payload block");
    assert_eq!(o0.data, o1.data);
    assert_eq!(o1.data, o2.data);
    // SAFETY: owned shared payload.
    assert_eq!(unsafe { refcount(o0.data) }, 3);

    // Output 0 injects an AVC caption SEI via copy-on-write (as add_caption() does).
    let caption_sei = [
        0x00, 0x00, 0x00, 0x01, 0x06, 0x04, 0x05, 0xB5, 0x00, 0x31, 0x80,
    ];
    // SAFETY: o0 holds an owned refcounted packet.
    unsafe { cow_append_caption(&mut o0, &caption_sei) };

    assert_ne!(
        o0.data, o1.data,
        "caption COW must allocate a distinct buffer"
    );
    assert_eq!(
        o1.data, o2.data,
        "sibling outputs still share original payload"
    );
    // SAFETY: both buffers are live refcounted blocks.
    unsafe {
        assert_eq!(
            refcount(o0.data),
            1,
            "caption buffer owned exclusively by o0"
        );
        assert_eq!(refcount(o1.data), 2, "shared refcount decremented 3 -> 2");
        let b0 = core::slice::from_raw_parts(o0.data, o0.size);
        let b1 = core::slice::from_raw_parts(o1.data, o1.size);
        let b2 = core::slice::from_raw_parts(o2.data, o2.size);
        assert_eq!(&b0[..expected.len()], expected.as_slice());
        assert_eq!(&b0[expected.len()..], &caption_sei);
        assert_eq!(b1, expected.as_slice());
        assert_eq!(b2, expected.as_slice());
    }

    // Release o0 first (frees caption buffer only), then o2, then o1.
    // SAFETY: each holds one valid reference.
    unsafe {
        obs_encoder_packet_release(&raw mut o0);
        assert_eq!(refcount(o1.data), 2);
        obs_encoder_packet_release(&raw mut o2);
        assert_eq!(refcount(o1.data), 1);
        assert_eq!(
            core::slice::from_raw_parts(o1.data, o1.size),
            expected.as_slice()
        );
        obs_encoder_packet_release(&raw mut o1);
    }
    assert_eq!(
        live(),
        allocs_before,
        "zero leaks after caption COW + release"
    );
}

/// First-keyframe SEI prepend (`send_first_video_packet`) builds a temporary
/// buffer with a distinct address & size. It must receive its own owned copy
/// without aliasing or corrupting sibling outputs that share the raw packet.
#[test]
fn sei_first_keyframe_does_not_alias_or_corrupt_siblings() {
    if !isolated(concat!(
        module_path!(),
        "::sei_first_keyframe_does_not_alias_or_corrupt_siblings"
    )) {
        return;
    }

    let mut raw = make_idr_payload(64 * 1024, 0x7E);
    let expected_raw = raw.clone();
    let sei_prefix = [0x00, 0x00, 0x00, 0x01, 0x06, 0xAA, 0xBB, 0xCC];
    let mut sei_buf = Vec::with_capacity(sei_prefix.len() + raw.len());
    sei_buf.extend_from_slice(&sei_prefix);
    sei_buf.extend_from_slice(&raw);
    let expected_sei = sei_buf.clone();

    let src_raw = video_packet(&mut raw, 1, ptr::null_mut());
    let src_sei = video_packet(&mut sei_buf, 1, ptr::null_mut());

    let allocs_before = live();
    let (mut p_sei, mut p_sib1, mut p_sib2) = {
        // SAFETY: valid packets for the fan-out scope.
        unsafe {
            with_fanout_scope(&raw const src_raw, 3, || {
                // Callback 2: first keyframe with SEI prepend.
                let a = acquire_packet(&src_sei);
                // Callback 1 & 0: already-started siblings receive raw packet.
                let b = acquire_packet(&src_raw);
                let c = acquire_packet(&src_raw);
                (a, b, c)
            })
        }
    };
    // Overwrite and drop the temporary SEI buffer (as send_first_video_packet does).
    sei_buf.fill(0xFF);
    drop(sei_buf);
    raw.fill(0x00);

    // Must allocate exactly 2 blocks: 1 for SEI copy + 1 shared for sib1 & sib2.
    assert_eq!(live() - allocs_before, 2);
    assert_ne!(p_sei.data, p_sib1.data);
    assert_eq!(p_sib1.data, p_sib2.data);
    // SAFETY: owned refcounted packets.
    unsafe {
        assert_eq!(refcount(p_sei.data), 1);
        assert_eq!(refcount(p_sib1.data), 2);
        assert_eq!(
            core::slice::from_raw_parts(p_sei.data, p_sei.size),
            expected_sei.as_slice()
        );
        assert_eq!(
            core::slice::from_raw_parts(p_sib1.data, p_sib1.size),
            expected_raw.as_slice()
        );
        obs_encoder_packet_release(&raw mut p_sei);
        obs_encoder_packet_release(&raw mut p_sib1);
        obs_encoder_packet_release(&raw mut p_sib2);
    }
    assert_eq!(live(), allocs_before);
}

/// (c) Mixed release order & async consumer retention (`obs_encoder_packet_ref`)
/// past sibling teardown must have zero UAF and zero `bnum_allocs()` leaks.
#[test]
fn mixed_release_order_and_async_retention_no_uaf_or_leak() {
    if !isolated(concat!(
        module_path!(),
        "::mixed_release_order_and_async_retention_no_uaf_or_leak"
    )) {
        return;
    }

    let allocs_before = live();
    let mut retained: Vec<(encoder_packet, Vec<u8>)> = Vec::new();

    for frame in 0..5u8 {
        let mut raw = make_idr_payload(64 * 1024, frame.wrapping_mul(17));
        let expected = raw.clone();
        let src = video_packet(&mut raw, i64::from(frame), ptr::null_mut());

        let before_frame = live();
        let (mut o0, mut o1, mut o2, mut o3) = {
            // SAFETY: valid packet for the fan-out scope.
            unsafe {
                with_fanout_scope(&raw const src, 4, || {
                    let a = acquire_packet(&src);
                    let b = acquire_packet(&src);
                    let c = acquire_packet(&src);
                    let d = acquire_packet(&src);
                    (a, b, c, d)
                })
            }
        };
        assert_eq!(live() - before_frame, 1, "1 shared allocation per frame");
        assert_eq!(o0.data, o1.data);
        assert_eq!(o1.data, o2.data);
        assert_eq!(o2.data, o3.data);

        // Async consumer (e.g. Replay Buffer / RTMP queue) retains a ref from o2.
        let mut async_held = encoder_packet::default();
        // SAFETY: o2 is an owned refcounted packet.
        unsafe {
            obs_encoder_packet_ref(&raw mut async_held, &raw mut o2);
            assert_eq!(refcount(async_held.data), 5);
            // Release all 4 live outputs immediately in scrambled order.
            obs_encoder_packet_release(&raw mut o3);
            obs_encoder_packet_release(&raw mut o0);
            obs_encoder_packet_release(&raw mut o2);
            obs_encoder_packet_release(&raw mut o1);
            assert_eq!(refcount(async_held.data), 1);
        }
        retained.push((async_held, expected));
    }

    // All sibling outputs are gone; every retained packet must still be intact.
    assert_eq!(live() - allocs_before, 5);
    for (mut pkt, expected) in retained.into_iter().rev() {
        // SAFETY: retained holds the last reference to this packet.
        unsafe {
            assert_eq!(refcount(pkt.data), 1);
            assert_eq!(
                core::slice::from_raw_parts(pkt.data, pkt.size),
                expected.as_slice()
            );
            obs_encoder_packet_release(&raw mut pkt);
        }
    }
    assert_eq!(
        live(),
        allocs_before,
        "zero leaks after async retention release"
    );
}

/// Single-output bypass, zero-consumer drop (0 allocations), nested re-entrant
/// fan-out scopes, and NULL-data safety.
#[test]
fn edge_cases_single_output_zero_consumer_nested_and_null() {
    if !isolated(concat!(
        module_path!(),
        "::edge_cases_single_output_zero_consumer_nested_and_null"
    )) {
        return;
    }

    let allocs_before = live();

    // 1. Multi-output where all callbacks drop (inactive / waiting for keyframe): 0 allocs.
    let mut raw = make_idr_payload(16 * 1024, 0x22);
    let src = video_packet(&mut raw, 0, ptr::null_mut());
    // SAFETY: valid packet.
    unsafe {
        with_fanout_scope(&raw const src, 4, || {
            // No consumer acquires the packet.
        });
    }
    assert_eq!(
        live(),
        allocs_before,
        "0 allocations when no consumer acquires"
    );

    // 2. Single callback (count == 1): fan-out stays inactive, acquires normally.
    // SAFETY: valid packet.
    let mut single = unsafe { with_fanout_scope(&raw const src, 1, || acquire_packet(&src)) };
    assert_eq!(live() - allocs_before, 1);
    // SAFETY: owned packet.
    unsafe {
        assert_eq!(refcount(single.data), 1);
        obs_encoder_packet_release(&raw mut single);
    }
    assert_eq!(live(), allocs_before);

    // 3. Nested / re-entrant fan-out scope restores outer scope cleanly.
    let mut inner_raw = make_idr_payload(8 * 1024, 0x99);
    let inner_src = video_packet(&mut inner_raw, 1, ptr::null_mut());
    // SAFETY: valid packets for nested scopes.
    let (mut outer_a, mut outer_b, mut inner_a, mut inner_b) = unsafe {
        with_fanout_scope(&raw const src, 2, || {
            let oa = acquire_packet(&src);
            let (ia, ib) = with_fanout_scope(&raw const inner_src, 2, || {
                (acquire_packet(&inner_src), acquire_packet(&inner_src))
            });
            let ob = acquire_packet(&src);
            (oa, ob, ia, ib)
        })
    };
    assert_eq!(live() - allocs_before, 2, "1 outer block + 1 inner block");
    assert_eq!(outer_a.data, outer_b.data);
    assert_eq!(inner_a.data, inner_b.data);
    assert_ne!(outer_a.data, inner_a.data);
    // SAFETY: owned packets.
    unsafe {
        obs_encoder_packet_release(&raw mut outer_a);
        obs_encoder_packet_release(&raw mut outer_b);
        obs_encoder_packet_release(&raw mut inner_a);
        obs_encoder_packet_release(&raw mut inner_b);
    }
    assert_eq!(live(), allocs_before);

    // 4. NULL-data packet bypasses sharing safely without panic or UB.
    let null_pkt = encoder_packet {
        data: ptr::null_mut(),
        size: 0,
        ..encoder_packet::default()
    };
    // SAFETY: valid zero-size packet with NULL data.
    let (mut n0, mut n1) = unsafe {
        with_fanout_scope(&raw const null_pkt, 2, || {
            (acquire_packet(&null_pkt), acquire_packet(&null_pkt))
        })
    };
    assert_ne!(
        n0.data, n1.data,
        "NULL source data must not match fan-out slot"
    );
    // SAFETY: owned packets.
    unsafe {
        obs_encoder_packet_release(&raw mut n0);
        obs_encoder_packet_release(&raw mut n1);
    }
    assert_eq!(live(), allocs_before);
}
