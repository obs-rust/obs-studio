//! Tier 1 & Tier 3 tests for `obs-asio`, part of `obs-tests-core`.

use obs_asio::clock_pll::AsioClockPll;
use obs_asio::{
    AsioDeviceBank, AsioSampleFormat, MONITORING_MIX_INDEX, OutputRoute, clear_hardware_buffer,
    compute_active_input_mask, convert_from_float, convert_to_float, decode_output_route,
    deinterleave_to_planar_f32, encode_output_route, interleave_from_planar_f32,
    is_blacklisted_driver,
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
