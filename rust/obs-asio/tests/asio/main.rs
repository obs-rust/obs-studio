//! Tier 1 & Tier 3 tests for `obs-asio`, part of `obs-tests-core`.

use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use obs_asio::clock_pll::AsioClockPll;
use obs_asio::ffi::{
    ObsAsioInputChunk, obs_asio_buffer_start_timestamp_ns, obs_asio_frames_to_ns,
    obs_asio_input_ring_clear, obs_asio_input_ring_create, obs_asio_input_ring_destroy,
    obs_asio_input_ring_drain_chunk, obs_asio_input_ring_push_planar,
    obs_asio_input_ring_take_overruns,
};
use obs_asio::{
    AsioDeviceBank, AsioInputRing, AsioSampleFormat, MONITORING_MIX_INDEX, OutputRoute,
    buffer_start_timestamp_ns, clear_hardware_buffer, compute_active_input_mask,
    convert_from_float, convert_to_float, decode_output_route, deinterleave_to_planar_f32,
    encode_output_route, frames_to_ns, interleave_from_planar_f32, is_blacklisted_driver,
};
use proptest::prelude::*;

#[test]
fn asio_sample_format_discriminants_and_roundtrip() {
    let cases = [
        (16, AsioSampleFormat::Int16Lsb, 1e-4f32),
        (17, AsioSampleFormat::Int24Lsb, 1e-5f32),
        (18, AsioSampleFormat::Int32Lsb, 1e-6f32),
        (19, AsioSampleFormat::Float32Lsb, 0.0f32),
        (24, AsioSampleFormat::Int32Lsb16, 1e-4f32),
        (27, AsioSampleFormat::Int32Lsb24, 1e-5f32),
    ];

    // Exercise SIMD main loops (8-wide AVX2 / 4-wide SSE2) plus odd scalar tails.
    let mut samples = Vec::with_capacity(37);
    for i in 0..37 {
        samples.push(((i as f32) / 18.0) - 1.0);
    }

    for (disc, expected, tol) in cases {
        let fmt = AsioSampleFormat::from_asio_type(disc).expect("supported format");
        assert_eq!(fmt, expected);
        let mut raw = vec![0u8; samples.len() * fmt.byte_stride()];
        let mut back = vec![0.0f32; samples.len()];
        convert_from_float(fmt, &samples, &mut raw);
        convert_to_float(fmt, &raw, &mut back);
        for (a, b) in samples.iter().zip(back.iter()) {
            assert!(
                (a - b).abs() <= tol,
                "format {fmt:?}: expected {a}, got {b} (tol {tol})"
            );
        }
    }
    assert!(AsioSampleFormat::from_asio_type(20).is_none());
    assert!(AsioSampleFormat::from_asio_type(999).is_none());
}

#[test]
fn asio_sample_format_clamps_extremes_and_nans() {
    let input = [
        -2.5f32,
        2.5,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        1.0,
        0.0,
        f32::NAN,
        1.5,
    ];
    for fmt in [
        AsioSampleFormat::Int16Lsb,
        AsioSampleFormat::Int24Lsb,
        AsioSampleFormat::Int32Lsb,
        AsioSampleFormat::Int32Lsb16,
        AsioSampleFormat::Int32Lsb24,
    ] {
        let mut raw = vec![0xAAu8; input.len() * fmt.byte_stride()];
        let mut back = vec![0.0f32; input.len()];
        convert_from_float(fmt, &input, &mut raw);
        convert_to_float(fmt, &raw, &mut back);
        assert!(back[0] <= -0.999 && back[0] >= -1.0, "{fmt:?}: {}", back[0]);
        assert!(back[1] >= 0.999 && back[1] <= 1.0, "{fmt:?}: {}", back[1]);
        assert_eq!(back[2], 0.0, "{fmt:?} NaN must clamp to 0");
        assert!(back[3] >= 0.999 && back[3] <= 1.0, "{fmt:?} +Inf");
        assert!(back[4] <= -0.999 && back[4] >= -1.0, "{fmt:?} -Inf");
        assert_eq!(back[8], 0.0, "{fmt:?} tail NaN must clamp to 0");
        clear_hardware_buffer(fmt, &mut raw, input.len());
        assert!(raw.iter().all(|&b| b == 0));
    }
}

#[test]
fn asio_output_route_codec_and_monitoring_track() {
    for mix in 0..=MONITORING_MIX_INDEX {
        for ch in 0..8 {
            let encoded = encode_output_route(mix, ch);
            assert_eq!(
                decode_output_route(encoded, 8),
                OutputRoute {
                    mix_index: mix as i32,
                    channel_index: ch as i32,
                }
            );
        }
    }
    assert_eq!(
        decode_output_route(-1, 2),
        OutputRoute {
            mix_index: -1,
            channel_index: -1,
        }
    );
    // Channel index out of range for stereo layout returns muted.
    let encoded_ch3 = encode_output_route(0, 3);
    assert_eq!(
        decode_output_route(encoded_ch3, 2),
        OutputRoute {
            mix_index: -1,
            channel_index: -1,
        }
    );
}

#[test]
fn asio_blacklist_and_active_input_mask() {
    assert!(is_blacklisted_driver("Realtek ASIO", false));
    assert!(is_blacklisted_driver("ASIO DirectX Full Duplex", false));
    assert!(is_blacklisted_driver("ASIO Multimedia Driver", false));
    assert!(!is_blacklisted_driver("Yamaha Steinberg USB ASIO", false));
    assert!(is_blacklisted_driver("Yamaha Steinberg USB ASIO", true));
    assert!(!is_blacklisted_driver("ReaRoute ASIO (x64)", true));

    let client_a = [4, 5, -1, -1];
    let client_b = [5, 31];
    let mask = compute_active_input_mask(&[&client_a, &client_b]);
    assert_eq!(mask, (1u64 << 4) | (1u64 << 5) | (1u64 << 31));
}

#[test]
fn asio_device_bank_single_pass_render_and_rt_state() {
    let bank = AsioDeviceBank::new(4, 64).expect("valid bank");
    assert_eq!(bank.output_channels(), 4);

    bank.set_cached_audio_info(2, 2);
    assert_eq!(bank.cached_audio_info(), (2, 2));

    bank.set_active_input_mask((1u64 << 2) | (1u64 << 7));
    assert_eq!(bank.active_input_mask(), (1u64 << 2) | (1u64 << 7));

    // Deferred RT time-info compatibility warning fires once.
    assert!(!bank.take_time_info_compat_warning());
    bank.note_time_info_compat();
    bank.note_time_info_compat();
    assert!(bank.take_time_info_compat_warning());
    assert!(!bank.take_time_info_compat_warning());

    // Producer writes 96 frames; RT consumer renders 64 frames directly to Int24LSB,
    // then 64 frames with trailing 32-frame underrun zero-fill.
    let samples: Vec<f32> = (0..96).map(|i| ((i as f32) / 48.0) - 1.0).collect();
    assert_eq!(bank.write_output(1, &samples), 96);

    let fmt = AsioSampleFormat::Int24Lsb;
    let mut hw = vec![0xFFu8; 64 * fmt.byte_stride()];
    assert_eq!(bank.render_output_channel(1, fmt, &mut hw, 64), 64);

    let mut back = vec![0.0f32; 64];
    convert_to_float(fmt, &hw, &mut back);
    for i in 0..64 {
        assert!((back[i] - samples[i]).abs() < 1e-5, "idx {i}");
    }

    // Remaining 32 frames + 32 frames of zero-filled silence.
    hw.fill(0xFF);
    assert_eq!(bank.render_output_channel(1, fmt, &mut hw, 64), 32);
    convert_to_float(fmt, &hw, &mut back);
    for i in 0..32 {
        assert!((back[i] - samples[64 + i]).abs() < 1e-5, "tail {i}");
    }
    for (offset, &val) in back[32..64].iter().enumerate() {
        assert_eq!(val, 0.0, "underrun silence {}", 32 + offset);
    }

    // Request clear from control thread, honored on RT poll.
    assert_eq!(bank.write_output(0, &samples[..32]), 32);
    bank.request_clear();
    bank.poll_and_clear();
    assert_eq!(bank.render_output_channel(0, fmt, &mut hw, 32), 0);
}

/// Scalar reference matching upstream `plugins/win-asio/asio-format.c` for Tier 3 parity.
fn reference_convert_to_float(fmt: AsioSampleFormat, src: &[u8], dst: &mut [f32]) {
    let g16 = 1.0f64 / 32_768.0;
    let g24 = 1.0f64 / 0x7F_FFFF as f64;
    let g32 = 1.0f64 / 0x7FFF_FFFF as f64;
    match fmt {
        AsioSampleFormat::Float32Lsb => {
            for (&c, o) in src.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
                *o = f32::from_le_bytes(c);
            }
        }
        AsioSampleFormat::Int16Lsb => {
            for (&c, o) in src.as_chunks::<2>().0.iter().zip(dst.iter_mut()) {
                *o = (f64::from(i16::from_le_bytes(c)) * g16) as f32;
            }
        }
        AsioSampleFormat::Int24Lsb => {
            for (&c, o) in src.as_chunks::<3>().0.iter().zip(dst.iter_mut()) {
                let v = i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8;
                *o = (f64::from(v) * g24) as f32;
            }
        }
        AsioSampleFormat::Int32Lsb => {
            for (&c, o) in src.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
                let v = i32::from_le_bytes(c);
                *o = (f64::from(v) * g32) as f32;
            }
        }
        AsioSampleFormat::Int32Lsb16 => {
            for (&c, o) in src.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
                let v = i32::from_le_bytes(c);
                *o = (f64::from(v) * g16) as f32;
            }
        }
        AsioSampleFormat::Int32Lsb24 => {
            for (&c, o) in src.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
                let v = i32::from_le_bytes(c);
                *o = (f64::from(v) * g24) as f32;
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    #[test]
    fn simd_convert_to_float_matches_reference(
        samples in prop::collection::vec(any::<i32>(), 0..97)
    ) {
        for fmt in [
            AsioSampleFormat::Int16Lsb,
            AsioSampleFormat::Int24Lsb,
            AsioSampleFormat::Int32Lsb,
            AsioSampleFormat::Int32Lsb16,
            AsioSampleFormat::Int32Lsb24,
        ] {
            let stride = fmt.byte_stride();
            let mut raw = Vec::with_capacity(samples.len() * stride);
            for &s in &samples {
                match fmt {
                    AsioSampleFormat::Int16Lsb => raw.extend_from_slice(&(s as i16).to_le_bytes()),
                    AsioSampleFormat::Int24Lsb => {
                        let b = s.to_le_bytes();
                        raw.extend_from_slice(&b[..3]);
                    }
                    AsioSampleFormat::Int32Lsb => raw.extend_from_slice(&s.to_le_bytes()),
                    AsioSampleFormat::Int32Lsb16 => raw.extend_from_slice(&i32::from(s as i16).to_le_bytes()),
                    AsioSampleFormat::Int32Lsb24 => raw.extend_from_slice(&((s << 8) >> 8).to_le_bytes()),
                    AsioSampleFormat::Float32Lsb => unreachable!(),
                }
            }
            let mut got = vec![0.0f32; samples.len()];
            let mut expected = vec![0.0f32; samples.len()];
            convert_to_float(fmt, &raw, &mut got);
            reference_convert_to_float(fmt, &raw, &mut expected);
            for (g, e) in got.iter().zip(expected.iter()) {
                let ulp_diff = g.to_bits().abs_diff(e.to_bits());
                prop_assert!(ulp_diff <= 1, "{fmt:?}: got {g} vs expected {e} (ulp {ulp_diff})");
            }
        }
    }
}

#[test]
fn clock_pll_tracks_positive_and_negative_100ppm_skew() {
    for skew_ppm in [100.0f64, -100.0f64] {
        let nominal_rate = 48_000.0f64;
        let actual_rate = nominal_rate * (1.0 + skew_ppm * 1e-6);
        let block = 256u64;
        let mut pll = AsioClockPll::new(nominal_rate);

        let mut last_ts = 0u64;
        for step in 0u64..4_000 {
            let sample_pos = step * block;
            let ideal_host_ns = ((sample_pos as f64) * 1e9 / actual_rate) as u64;
            // Add synthetic +/-15 us OS scheduling jitter.
            let jitter_ns = ((step % 7) as i64 - 3) * 5_000;
            let host_now_ns = 1_000_000_000u64
                .wrapping_add(ideal_host_ns)
                .wrapping_add_signed(jitter_ns);
            let ts = pll.update(sample_pos, host_now_ns, None);
            if step > 0 {
                assert!(ts > last_ts, "PLL timestamps must be strictly monotonic");
            }
            last_ts = ts;
        }
        assert!(pll.is_locked(), "PLL must lock after 4000 callbacks");
        let ppm = pll.estimated_ppm();
        assert!(
            (ppm - skew_ppm).abs() < 15.0,
            "expected ~{skew_ppm} ppm, estimated {ppm} ppm"
        );
    }
}

#[test]
fn asio_bank_latencies_input_monitor_and_zero_copy_float32() {
    let bank = AsioDeviceBank::new(4, 128).expect("valid bank");
    bank.set_latencies(64, 192);
    assert_eq!(bank.latencies(), (64, 192));

    assert!(!bank.input_monitor_supported());
    bank.set_input_monitor_supported(true);
    assert!(bank.input_monitor_supported());

    // Push & render Float32Lsb directly across wraparound.
    let src: Vec<f32> = (0..128).map(|i| (i as f32) * 0.005).collect();
    assert_eq!(bank.write_output(0, &src), 128);
    let mut dst = vec![0u8; 128 * 4];
    let rendered = bank.render_output_channel(0, AsioSampleFormat::Float32Lsb, &mut dst, 128);
    assert_eq!(rendered, 128);
    let mut back = vec![0.0f32; 128];
    convert_to_float(AsioSampleFormat::Float32Lsb, &dst, &mut back);
    assert_eq!(back, src);
}

#[test]
fn fused_deinterleave_and_interleave_roundtrip() {
    let frames = 37usize;
    let ch0: Vec<f32> = (0..frames).map(|i| ((i as f32) / 18.0) - 1.0).collect();
    let ch1: Vec<f32> = (0..frames).map(|i| 1.0 - ((i as f32) / 18.0)).collect();

    for (fmt, tol) in [
        (AsioSampleFormat::Int16Lsb, 1e-4f32),
        (AsioSampleFormat::Int24Lsb, 1e-5f32),
        (AsioSampleFormat::Int32Lsb, 1e-6f32),
        (AsioSampleFormat::Float32Lsb, 0.0f32),
    ] {
        let mut interleaved = vec![0u8; frames * 2 * fmt.byte_stride()];
        interleave_from_planar_f32(fmt, &[&ch0, &ch1], &mut interleaved);

        let mut out0 = vec![0.0f32; frames];
        let mut out1 = vec![0.0f32; frames];
        deinterleave_to_planar_f32(fmt, &interleaved, &mut [&mut out0[..], &mut out1[..]]);

        for i in 0..frames {
            assert!(
                (out0[i] - ch0[i]).abs() <= tol,
                "{fmt:?} ch0[{i}]: got {} expected {}",
                out0[i],
                ch0[i]
            );
            assert!(
                (out1[i] - ch1[i]).abs() <= tol,
                "{fmt:?} ch1[{i}]: got {} expected {}",
                out1[i],
                ch1[i]
            );
        }
    }
}

#[test]
fn asio_buffer_start_timestamp_subtracts_block_duration_and_saturates() {
    // 48 frames @ 48 kHz = exactly 1 ms (1_000_000 ns).
    assert_eq!(frames_to_ns(48, 48_000), 1_000_000);
    // 128 frames @ 48 kHz = 2_666_666 ns.
    assert_eq!(frames_to_ns(128, 48_000), 2_666_666);
    // 512 frames @ 44.1 kHz = 11_609_977 ns.
    assert_eq!(frames_to_ns(512, 44_100), 11_609_977);
    assert_eq!(frames_to_ns(128, 0), 0);
    assert_eq!(frames_to_ns(0, 48_000), 0);

    let arrival_ns = 10_000_000_000u64;
    assert_eq!(
        buffer_start_timestamp_ns(arrival_ns, 128, 48_000),
        arrival_ns - 2_666_666
    );
    // Saturates at 0 instead of wrapping on small timestamps.
    assert_eq!(buffer_start_timestamp_ns(500_000, 48, 48_000), 0);
    // Zero sample rate returns arrival timestamp unchanged.
    assert_eq!(buffer_start_timestamp_ns(arrival_ns, 128, 0), arrival_ns);

    // PLL-smoothed callback-end timestamp converted to buffer-start stays strictly monotonic.
    let mut pll = AsioClockPll::new(48_000.0);
    let mut prev_start = 0u64;
    for step in 0u64..128 {
        let block = 64u32;
        let sample_pos = step * u64::from(block);
        let host_end_ns = 5_000_000_000 + frames_to_ns(sample_pos + u64::from(block), 48_000);
        let pll_end = pll.update(sample_pos, host_end_ns, None);
        let start = buffer_start_timestamp_ns(pll_end, block, 48_000);
        assert!(start < pll_end, "buffer start must precede callback end");
        if step > 0 {
            assert!(
                start > prev_start,
                "buffer-start timestamps must advance monotonically"
            );
        }
        prev_start = start;
    }
}

#[test]
fn asio_input_ring_push_drain_dynamic_mask_and_dma_isolation() {
    let ring = AsioInputRing::new(4, 256).expect("valid input ring");
    assert_eq!(ring.input_channels(), 4);
    assert!(ring.capacity_frames() >= 256);

    // Block 1: only channels 0 and 2 active. Mutate source buffers immediately after
    // push to verify ASIOSTFloat32LSB DMA buffers are copied inside bufferSwitch.
    let mut ch0_b1: Vec<f32> = (0..64).map(|i| (i as f32) * 0.01).collect();
    let mut ch2_b1: Vec<f32> = (0..64).map(|i| -(i as f32) * 0.01).collect();
    let expected_ch0_b1 = ch0_b1.clone();
    let expected_ch2_b1 = ch2_b1.clone();
    let empty: [f32; 0] = [];
    let t0 = buffer_start_timestamp_ns(1_000_000_000, 64, 48_000);
    assert!(ring.push_planar(
        &[&ch0_b1, &empty, &ch2_b1, &empty],
        64,
        (1u64 << 0) | (1u64 << 2),
        t0,
        48_000
    ));
    // Simulate driver reusing DMA buffer right after bufferSwitch returns.
    ch0_b1.fill(99.0);
    ch2_b1.fill(-99.0);

    // Block 2: all 4 channels active — channels 1 & 3 join dynamically without desync.
    let ch0_b2: Vec<f32> = (0..64).map(|i| 0.5 + (i as f32) * 0.001).collect();
    let ch1_b2: Vec<f32> = (0..64).map(|i| 0.25 + (i as f32) * 0.001).collect();
    let ch2_b2: Vec<f32> = (0..64).map(|i| -0.25 - (i as f32) * 0.001).collect();
    let ch3_b2: Vec<f32> = (0..64).map(|i| -0.5 - (i as f32) * 0.001).collect();
    let t1 = t0 + frames_to_ns(64, 48_000);
    assert!(ring.push_planar(
        &[&ch0_b2, &ch1_b2, &ch2_b2, &ch3_b2],
        64,
        0b1111,
        t1,
        48_000
    ));

    // Block 3: all channels muted (active_mask == 0) still delivers timing/silence block.
    let t2 = t1 + frames_to_ns(64, 48_000);
    assert!(ring.push_planar(&[&empty, &empty, &empty, &empty], 64, 0, t2, 48_000));

    let mut out0 = vec![0.0f32; 64];
    let mut out1 = vec![0.0f32; 64];
    let mut out2 = vec![0.0f32; 64];
    let mut out3 = vec![0.0f32; 64];

    let c1 = ring
        .drain_chunk(&mut [&mut out0, &mut out1, &mut out2, &mut out3], 64)
        .expect("block 1");
    assert_eq!(c1.frames, 64);
    assert_eq!(c1.active_mask, (1u64 << 0) | (1u64 << 2));
    assert_eq!(c1.timestamp_ns, t0);
    assert_eq!(c1.sample_rate, 48_000);
    assert_eq!(out0, expected_ch0_b1);
    assert_eq!(out2, expected_ch2_b1);

    let c2 = ring
        .drain_chunk(&mut [&mut out0, &mut out1, &mut out2, &mut out3], 64)
        .expect("block 2");
    assert_eq!(c2.frames, 64);
    assert_eq!(c2.active_mask, 0b1111);
    assert_eq!(c2.timestamp_ns, t1);
    assert_eq!(out0, ch0_b2);
    assert_eq!(out1, ch1_b2);
    assert_eq!(out2, ch2_b2);
    assert_eq!(out3, ch3_b2);

    let c3 = ring
        .drain_chunk(&mut [&mut out0, &mut out1, &mut out2, &mut out3], 64)
        .expect("block 3");
    assert_eq!(c3.frames, 64);
    assert_eq!(c3.active_mask, 0);
    assert_eq!(c3.timestamp_ns, t2);

    assert!(
        ring.drain_chunk(&mut [&mut out0, &mut out1, &mut out2, &mut out3], 64)
            .is_none()
    );
}

#[test]
fn asio_input_ring_multi_chunk_drain_advances_timestamps_monotonically() {
    let ring = AsioInputRing::new(2, 2048).expect("valid input ring");
    let ch0: Vec<f32> = (0..1024).map(|i| i as f32).collect();
    let ch1: Vec<f32> = (0..1024).map(|i| -(i as f32)).collect();
    let t0 = 10_000_000_000u64;

    assert!(ring.push_planar(&[&ch0, &ch1], 1024, 0b11, t0, 48_000));
    // Push a second block with a regressed timestamp to verify monotonicity clamping.
    let small0 = vec![42.0f32; 64];
    let small1 = vec![-42.0f32; 64];
    assert!(ring.push_planar(&[&small0, &small1], 64, 0b11, t0, 48_000));

    let mut out0 = vec![0.0f32; 256];
    let mut out1 = vec![0.0f32; 256];
    let mut collected0 = Vec::with_capacity(1024);
    let mut collected1 = Vec::with_capacity(1024);
    let mut timestamps = Vec::new();

    for idx in 0..4 {
        let chunk = ring
            .drain_chunk(&mut [&mut out0, &mut out1], 256)
            .expect("sub-chunk");
        assert_eq!(chunk.frames, 256);
        assert_eq!(chunk.timestamp_ns, t0 + frames_to_ns(idx * 256, 48_000));
        collected0.extend_from_slice(&out0);
        collected1.extend_from_slice(&out1);
        timestamps.push(chunk.timestamp_ns);
    }
    assert_eq!(collected0, ch0);
    assert_eq!(collected1, ch1);

    let next = ring
        .drain_chunk(&mut [&mut out0, &mut out1], 256)
        .expect("regressed-ts block");
    assert_eq!(next.frames, 64);
    assert!(
        next.timestamp_ns > *timestamps.last().expect("prev ts"),
        "timestamps must never regress across chunks"
    );
    assert!(out0[..64].iter().all(|&v| v == 42.0));
    assert!(out1[..64].iter().all(|&v| v == -42.0));
}

#[test]
fn asio_input_ring_overrun_counting_and_atomic_take() {
    let ring = AsioInputRing::new(2, 128).expect("valid input ring");
    assert_eq!(ring.capacity_frames(), 128);

    let b0 = vec![1.0f32; 64];
    let b1 = vec![2.0f32; 64];
    let b2 = vec![3.0f32; 64];

    assert!(ring.push_planar(&[&b0, &b0], 64, 0b11, 1_000_000, 48_000));
    assert!(ring.push_planar(&[&b1, &b1], 64, 0b11, 2_333_333, 48_000));
    assert_eq!(ring.take_overruns(), (0, 0));

    // Ring is full: 3rd and 4th pushes must fail without blocking or corrupting queued data.
    assert!(!ring.push_planar(&[&b2, &b2], 64, 0b11, 3_666_666, 48_000));
    assert!(!ring.push_planar(&[&b2, &b2], 64, 0b11, 5_000_000, 48_000));
    assert_eq!(ring.take_overruns(), (2, 128));
    // Taking resets counters atomically.
    assert_eq!(ring.take_overruns(), (0, 0));

    // Previously queued blocks remain intact.
    let mut out0 = vec![0.0f32; 64];
    let mut out1 = vec![0.0f32; 64];
    let c0 = ring
        .drain_chunk(&mut [&mut out0, &mut out1], 64)
        .expect("block 0");
    assert_eq!(c0.frames, 64);
    assert!(out0.iter().all(|&v| v == 1.0));
    assert!(out1.iter().all(|&v| v == 1.0));

    // Space freed: a new push now succeeds.
    assert!(ring.push_planar(&[&b2, &b2], 64, 0b11, 6_333_333, 48_000));

    let c1 = ring
        .drain_chunk(&mut [&mut out0, &mut out1], 64)
        .expect("block 1");
    assert_eq!(c1.frames, 64);
    assert!(out0.iter().all(|&v| v == 2.0));

    let c2 = ring
        .drain_chunk(&mut [&mut out0, &mut out1], 64)
        .expect("block 2");
    assert_eq!(c2.frames, 64);
    assert!(out0.iter().all(|&v| v == 3.0));
}

#[test]
fn asio_input_ring_non_blocking_producer_under_stalled_consumer() {
    let ring = Arc::new(AsioInputRing::new(2, 256).expect("valid input ring"));
    let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
    let producer_tid = thread::current().id();

    let ring_c = Arc::clone(&ring);
    let gate_c = Arc::clone(&gate);
    let consumer = thread::spawn(move || {
        let consumer_tid = thread::current().id();
        assert_ne!(
            consumer_tid, producer_tid,
            "consumer must execute off the RT producer thread"
        );
        // Signal ready, then stall until producer finishes pushing all blocks
        // (simulating an RNNoise/VST filter or audio mutex stall on the consumer).
        let (lock, cv) = &*gate_c;
        {
            let mut state = lock.lock().expect("gate lock");
            state.0 = true;
            cv.notify_all();
            while !state.1 {
                state = cv.wait(state).expect("gate wait");
            }
        }

        let mut out0 = vec![0.0f32; 64];
        let mut out1 = vec![0.0f32; 64];
        let mut drained = Vec::new();
        while let Some(chunk) = ring_c.drain_chunk(&mut [&mut out0, &mut out1], 64) {
            drained.push((chunk, out0[0], out1[0]));
        }
        let overruns = ring_c.take_overruns();
        (drained, overruns)
    });

    // Wait until consumer thread is parked in its simulated stall.
    let (lock, cv) = &*gate;
    {
        let mut state = lock.lock().expect("gate lock");
        while !state.0 {
            state = cv.wait(state).expect("ready wait");
        }
    }

    // Producer pushes 8 blocks of 64 frames into a 256-frame ring while consumer is
    // completely stalled: first 4 enqueue immediately, next 4 drop without blocking.
    let mut accepted = 0usize;
    let mut dropped = 0usize;
    for blk in 0u64..8 {
        let s0 = vec![(blk + 1) as f32; 64];
        let s1 = vec![-((blk + 1) as f32); 64];
        let ts = buffer_start_timestamp_ns(
            1_000_000_000 + frames_to_ns((blk + 1) * 64, 48_000),
            64,
            48_000,
        );
        if ring.push_planar(&[&s0, &s1], 64, 0b11, ts, 48_000) {
            accepted += 1;
        } else {
            dropped += 1;
        }
    }
    assert_eq!(accepted, 4);
    assert_eq!(dropped, 4);

    // Release stalled consumer and verify drained audio + overruns.
    {
        let mut state = lock.lock().expect("gate lock");
        state.1 = true;
        cv.notify_all();
    }

    let (drained, overruns) = consumer.join().expect("consumer thread");
    assert_eq!(drained.len(), 4);
    assert_eq!(overruns, (4, 256));
    for (idx, (chunk, v0, v1)) in drained.iter().enumerate() {
        assert_eq!(chunk.frames, 64);
        assert_eq!(*v0, (idx + 1) as f32);
        assert_eq!(*v1, -((idx + 1) as f32));
        if idx > 0 {
            assert!(chunk.timestamp_ns > drained[idx - 1].0.timestamp_ns);
        }
    }
}

#[test]
fn asio_input_ring_ffi_roundtrip_and_clear() {
    assert_eq!(obs_asio_frames_to_ns(96, 48_000), 2_000_000);
    assert_eq!(
        obs_asio_buffer_start_timestamp_ns(10_000_000, 96, 48_000),
        8_000_000
    );

    let ring = obs_asio_input_ring_create(2, 128);
    assert!(!ring.is_null());

    let ch0 = vec![0.25f32; 64];
    let ch1 = vec![-0.75f32; 64];
    let in_ptrs = [ch0.as_ptr(), ch1.as_ptr()];

    let mut out0 = vec![0.0f32; 64];
    let mut out1 = vec![0.0f32; 64];
    let out_ptrs = [out0.as_mut_ptr(), out1.as_mut_ptr()];
    let mut chunk = ObsAsioInputChunk {
        frames: 0,
        sample_rate: 0,
        active_mask: 0,
        timestamp_ns: 0,
    };

    // SAFETY: pointers and lengths match the allocated vectors above.
    unsafe {
        assert!(obs_asio_input_ring_push_planar(
            ring,
            in_ptrs.as_ptr(),
            2,
            64,
            0b11,
            8_000_000,
            48_000,
        ));
        assert!(obs_asio_input_ring_drain_chunk(
            ring,
            out_ptrs.as_ptr(),
            2,
            64,
            &mut chunk,
        ));
        assert_eq!(chunk.frames, 64);
        assert_eq!(chunk.sample_rate, 48_000);
        assert_eq!(chunk.active_mask, 0b11);
        assert_eq!(chunk.timestamp_ns, 8_000_000);
        assert_eq!(out0, ch0);
        assert_eq!(out1, ch1);

        // Push then clear: ring becomes empty.
        assert!(obs_asio_input_ring_push_planar(
            ring,
            in_ptrs.as_ptr(),
            2,
            64,
            0b11,
            9_333_333,
            48_000,
        ));
        obs_asio_input_ring_clear(ring);
        assert!(!obs_asio_input_ring_drain_chunk(
            ring,
            out_ptrs.as_ptr(),
            2,
            64,
            &mut chunk,
        ));

        let mut events = 99u64;
        let mut frames = 99u64;
        obs_asio_input_ring_take_overruns(ring, &mut events, &mut frames);
        assert_eq!((events, frames), (0, 0));

        obs_asio_input_ring_destroy(ring);
    }
}
