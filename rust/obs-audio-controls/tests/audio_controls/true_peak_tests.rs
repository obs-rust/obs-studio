use obs_audio_controls::peak::{true_peak, true_peak_scalar};

#[test]
fn paired_true_peak_matches_scalar_at_packet_boundaries_and_exceptional_inputs() {
    let history = [-0.375, 0.75, -0.0, 0.125];
    for frames in [
        0usize, 1, 3, 4, 63, 64, 127, 128, 255, 256, 257, 259, 260, 264, 268, 480, 1024, 1027,
    ] {
        // Deliberately unaligned sample plane, including an unprocessed tail.
        let mut storage = vec![0.0f32; frames + 5];
        let samples = &mut storage[1..];
        for (i, sample) in samples[..frames].iter_mut().enumerate() {
            let x = i16::try_from((i * 197 + 41) % 8192).unwrap() - 4096;
            *sample = f32::from(x) / 4096.0;
        }
        samples[frames / 4 * 4..].fill(f32::NAN);
        let check = |prev, samples: &[f32]| {
            let expected = true_peak_scalar(prev, samples, frames);
            let actual = true_peak(prev, samples, frames);
            assert_eq!(actual.to_bits(), expected.to_bits(), "frames={frames}");
        };
        check(history, samples);
        let consumed = frames / 4 * 4;
        if consumed > 0 {
            for at in [0, consumed / 2, consumed - 1] {
                let old = samples[at];
                for special in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
                    samples[at] = special;
                    check(history, samples);
                }
                samples[at] = old;
            }
        }
        if consumed >= 256 && consumed % 16 != 0 {
            // The final sample's absolute value exceeds its interpolation
            // contributions: the preflight's residual groups must count it.
            samples[..consumed].fill(0.0);
            samples[consumed - 1] = -0.75;
            assert_eq!(
                true_peak([0.0; 4], samples, frames).to_bits(),
                0.75_f32.to_bits(),
            );
        }
        check([f32::NAN, 0.0, -0.0, 0.0], samples);
        samples[..consumed].fill(-0.0);
        check([-0.0; 4], samples);
        samples[..consumed].fill(f32::from_bits(1));
        check([-0.0; 4], samples);
    }
}
