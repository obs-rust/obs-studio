//! Tier 1 tests for `obs-asio`, part of `obs-tests-core`.

use obs_asio::{
    AsioSampleFormat, MONITORING_MIX_INDEX, OutputRoute, compute_active_input_mask,
    convert_from_float, convert_to_float, decode_output_route, encode_output_route,
    is_blacklisted_driver,
};

#[test]
fn asio_sample_format_discriminants_and_roundtrip() {
    let cases = [
        (16, AsioSampleFormat::Int16Lsb, 1e-4f32),
        (17, AsioSampleFormat::Int24Lsb, 1e-5f32),
        (18, AsioSampleFormat::Int32Lsb, 1e-6f32),
        (19, AsioSampleFormat::Float32Lsb, 0.0f32),
        (20, AsioSampleFormat::Int32Lsb16, 1e-4f32),
        (22, AsioSampleFormat::Int32Lsb24, 1e-5f32),
    ];

    let samples = [-1.0f32, -0.5, 0.0, 0.25, 0.5, 0.999];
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
    assert!(AsioSampleFormat::from_asio_type(999).is_none());
}

#[test]
fn asio_output_route_codec_and_monitoring_track() {
    let encoded = encode_output_route(MONITORING_MIX_INDEX, 1);
    assert_eq!(
        decode_output_route(encoded, 2),
        OutputRoute {
            mix_index: MONITORING_MIX_INDEX as i32,
            channel_index: 1,
        }
    );
    assert_eq!(
        decode_output_route(-1, 2),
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
    assert!(!is_blacklisted_driver("Yamaha Steinberg USB ASIO", false));
    assert!(is_blacklisted_driver("Yamaha Steinberg USB ASIO", true));
    assert!(!is_blacklisted_driver("ReaRoute ASIO (x64)", true));

    let client_a = [4, 5, -1, -1];
    let client_b = [5, 31];
    let mask = compute_active_input_mask(&[&client_a, &client_b]);
    assert_eq!(mask, (1u64 << 4) | (1u64 << 5) | (1u64 << 31));
}
