//! Tier 1: wrapper decisions, using a scripted kernel host. Actual FFmpeg
//! sample fidelity remains covered by unchanged test_audio_resampler_api.c.
use obs_media_io::audio_resampler::{Event, Host, Info, Resampler};

#[derive(Default)]
struct Kernel {
    calls: Vec<String>,
    result: i32,
    delay: i64,
    init_error: i32,
    comp_error: i32,
    allocation_fails: bool,
    matrix_error: i32,
    copy_fails: bool,
}
impl Host for Kernel {
    type Input = ();
    fn alloc(&mut self, dst: Info, src: Info) -> bool {
        self.calls.push(format!("alloc {dst:?} {src:?}"));
        !self.allocation_fails
    }
    fn matrix(&mut self, row: &[f64; 8]) -> i32 {
        self.calls.push(format!("matrix {row:?}"));
        self.matrix_error
    }
    fn init(&mut self) -> i32 {
        self.init_error
    }
    fn compensate(&mut self, delta: i32, distance: i32) -> i32 {
        self.calls.push(format!("comp {delta} {distance}"));
        self.comp_error
    }
    fn delay(&mut self, base: i64) -> i64 {
        self.calls.push(format!("delay {base}"));
        if base == 1_000_000_000 {
            self.delay * 1_000_000_000 / 48000
        } else {
            self.delay
        }
    }
    fn rescale(&mut self, v: i64, n: i64, d: i64) -> i64 {
        self.calls.push(format!("rescale {v} {n} {d}"));
        (v * n + d - 1) / d
    }
    fn resize(&mut self, channels: u32, frames: i32, format: i32) {
        self.calls
            .push(format!("resize {channels} {frames} {format}"));
    }
    fn convert(&mut self, capacity: i32, _: (), frames: i32) -> i32 {
        self.calls.push(format!("convert {capacity} {frames}"));
        self.result
    }
    fn copy(&mut self, _: &(), frames: i32) -> bool {
        self.calls.push(format!("copy {frames}"));
        !self.copy_fails
    }
    fn log(&mut self, event: Event) {
        self.calls.push(format!("log {event:?}"));
    }
}
fn info(rate: u32, format: i32, speakers: i32) -> Info {
    Info {
        rate,
        format,
        speakers,
    }
}
fn stereo(format: i32) -> Info {
    info(48000, format, 2)
}

#[test]
fn invalid_sample_rate() {
    // FFmpeg owns validation; both directions must propagate its error.
    for (src, dst) in [(0, 48000), (48000, 0)] {
        assert!(
            Resampler::create(
                Kernel {
                    init_error: -22,
                    ..Kernel::default()
                },
                info(dst, 4, 2),
                info(src, 4, 2)
            )
            .is_none()
        );
    }
}
#[test]
fn unknown_format_is_s16() {
    for (src, dst) in [(0, 4), (4, 0)] {
        let mut rs = Resampler::create(
            Kernel {
                result: 5,
                ..Kernel::default()
            },
            info(48000, dst, 1),
            info(48000, src, 1),
        )
        .unwrap();
        let mut offset = u64::MAX;
        assert_eq!(rs.resample((), 5, &mut offset), Some(5));
        assert_eq!(offset, 0);
        assert!(
            rs.host
                .calls
                .contains(&format!("resize 1 5 {}", if dst == 0 { 1 } else { 3 }))
        );
        assert_eq!(rs.planes, 1);
    }
}
#[test]
fn planar_to_packed_and_buffer_growth() {
    let mut rs = Resampler::create(Kernel::default(), stereo(4), stereo(8)).unwrap();
    for frames in [16, 1024, 32, 1024] {
        rs.host.result = frames;
        rs.set_error(0);
        let mut offset = u64::MAX;
        assert_eq!(
            rs.resample((), u32::try_from(frames).unwrap(), &mut offset),
            Some(u32::try_from(frames).unwrap())
        );
        assert_eq!(offset, 0);
        assert_eq!(rs.planes, 1);
    }
    assert_eq!(
        rs.host
            .calls
            .iter()
            .filter(|s| s.starts_with("resize"))
            .collect::<Vec<_>>(),
        vec!["resize 2 16 3", "resize 2 1024 3"]
    );
}
#[test]
fn packed_to_planar() {
    let mut rs = Resampler::create(
        Kernel {
            result: 3,
            ..Kernel::default()
        },
        stereo(8),
        stereo(4),
    )
    .unwrap();
    let mut offset = u64::MAX;
    assert_eq!(rs.resample((), 3, &mut offset), Some(3));
    assert_eq!(offset, 0);
    assert_eq!(rs.planes, 2);
    assert!(rs.host.calls.contains(&"resize 2 3 8".into()));
}
#[test]
fn mono_upmix() {
    let mut rs = Resampler::create(
        Kernel {
            result: 5,
            ..Kernel::default()
        },
        stereo(8),
        info(48000, 4, 1),
    )
    .unwrap();
    assert!(
        rs.host
            .calls
            .contains(&"matrix [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]".into())
    );
    let mut offset = u64::MAX;
    assert_eq!(rs.resample((), 5, &mut offset), Some(5));
    assert_eq!(offset, 0);
    assert_eq!(rs.planes, 2);
}
#[test]
fn rate_conversion_delay() {
    let mut rs =
        Resampler::create(Kernel::default(), info(24000, 4, 1), info(48000, 4, 1)).unwrap();
    let mut total = 0;
    for call in 0..100 {
        rs.host.delay = if call == 0 { 0 } else { 32 };
        rs.host.result = if call == 0 { 224 } else { 240 };
        let mut offset = u64::MAX;
        let frames = rs.resample((), 480, &mut offset).unwrap();
        assert!(frames > 0 && frames <= 240);
        if call == 0 {
            assert_eq!(offset, 0)
        } else {
            assert!(offset > 0 && offset < 2_000_000)
        }
        total += frames;
    }
    assert!((24000 - 64..24000).contains(&total));
    assert!(rs.host.calls.contains(&"resize 1 256 3".into()));
}
#[test]
fn errors_and_compensation_bookkeeping() {
    assert!(
        Resampler::create(
            Kernel {
                allocation_fails: true,
                ..Kernel::default()
            },
            stereo(4),
            stereo(4)
        )
        .is_none()
    );
    let mut rs = Resampler::create(
        Kernel {
            result: -5,
            ..Kernel::default()
        },
        stereo(4),
        stereo(4),
    )
    .unwrap();
    rs.set_error(20_000_000);
    let mut offset = 123;
    rs.host.comp_error = -22;
    assert_eq!(rs.resample((), 480, &mut offset), None);
    assert_eq!(offset, 123);
    rs.host.comp_error = 0;
    assert_eq!(rs.resample((), 480, &mut offset), None);
    assert_eq!(offset, 0);
    assert_eq!(rs.compensation.output_samples, 0);
    rs.host.result = 480;
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    assert_eq!(rs.compensation.input_samples, 480);
    assert_eq!(rs.compensation.output_samples, 480);
    assert!(rs.host.calls.contains(&"resize 2 482 3".into()));
}

/// The FFmpeg kernel calls a packet made: what the same-format pass-through
/// (#6571) skips.
fn kernel_calls(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .map(String::as_str)
        .filter(|c| c.starts_with("delay") || c.starts_with("rescale") || c.starts_with("convert"))
        .collect()
}

#[test]
fn same_format_passes_through_without_the_kernel() {
    // Same rate, format and layout, compensation never engaged: FFmpeg would
    // copy and buffer nothing, so the core copies into its own planes (#6571).
    for (format, ffmpeg) in [(8, 8), (4, 3), (3, 2), (6, 6), (7, 7), (1, 0)] {
        let mut rs = Resampler::create(
            Kernel {
                result: -99,
                ..Kernel::default()
            },
            stereo(format),
            stereo(format),
        )
        .unwrap();
        for frames in [16u32, 1024, 32, 1024] {
            let mut offset = u64::MAX;
            assert_eq!(rs.resample((), frames, &mut offset), Some(frames));
            assert_eq!(offset, 0);
        }
        assert_eq!(kernel_calls(&rs.host.calls), Vec::<&str>::new());
        assert_eq!(
            rs.host
                .calls
                .iter()
                .filter(|c| c.starts_with("resize") || c.starts_with("copy"))
                .collect::<Vec<_>>(),
            vec![
                &format!("resize 2 16 {ffmpeg}"),
                "copy 16",
                &format!("resize 2 1024 {ffmpeg}"),
                "copy 1024",
                "copy 32",
                "copy 1024",
            ]
        );
        assert_eq!(rs.compensation.input_samples, 0);
        assert_eq!(rs.compensation.output_samples, 0);
    }
}

#[test]
fn pass_through_ends_when_compensation_engages() {
    let mut rs = Resampler::create(
        Kernel {
            result: 480,
            ..Kernel::default()
        },
        stereo(8),
        stereo(8),
    )
    .unwrap();
    let mut offset = u64::MAX;
    // Enabled inside the dead band: the loop filter steps, nothing engages.
    rs.set_error(0);
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    assert!(rs.compensation.enabled && !rs.compensation.engaged);
    assert_eq!(kernel_calls(&rs.host.calls), Vec::<&str>::new());
    // Engaged: FFmpeg from here on, with the padded estimate, and it never
    // disengages, even once the error is back to 0.
    rs.set_error(20_000_000);
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    assert!(rs.compensation.engaged);
    rs.set_error(0);
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    let kernel = kernel_calls(&rs.host.calls);
    assert_eq!(
        kernel.iter().filter(|c| c.starts_with("convert")).count(),
        2,
        "{kernel:?}"
    );
    assert!(rs.host.calls.contains(&"convert 482 480".into()));
    assert!(rs.host.calls.contains(&"log Engage".into()));
    assert_eq!(
        rs.host
            .calls
            .iter()
            .filter(|c| c.starts_with("copy"))
            .count(),
        1
    );
    assert_eq!(rs.compensation.input_samples, 960);
    assert_eq!(rs.compensation.output_samples, 960);
}

#[test]
fn engaging_on_the_first_packet_never_passes_through() {
    let mut rs = Resampler::create(
        Kernel {
            result: 480,
            ..Kernel::default()
        },
        stereo(8),
        stereo(8),
    )
    .unwrap();
    rs.set_error(20_000_000);
    let mut offset = u64::MAX;
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    assert!(!rs.host.calls.iter().any(|c| c.starts_with("copy")));
    assert!(rs.host.calls.contains(&"convert 482 480".into()));
}

#[test]
fn any_difference_goes_through_the_kernel() {
    for (dst, src) in [
        (info(44100, 8, 2), info(48000, 8, 2)), // rate
        (stereo(4), stereo(8)),                 // format
        (stereo(8), info(48000, 8, 1)),         // layout (mono upmix)
        (info(48000, 0, 2), info(48000, 0, 2)), // unknown format
        (info(48000, 8, 0), info(48000, 8, 0)), // unknown layout
    ] {
        let mut rs = Resampler::create(
            Kernel {
                result: 7,
                ..Kernel::default()
            },
            dst,
            src,
        )
        .unwrap();
        let mut offset = u64::MAX;
        assert_eq!(rs.resample((), 7, &mut offset), Some(7), "{dst:?} {src:?}");
        assert!(
            !rs.host.calls.iter().any(|c| c.starts_with("copy")),
            "{dst:?} {src:?}"
        );
        assert!(
            rs.host.calls.iter().any(|c| c.starts_with("convert")),
            "{dst:?} {src:?}"
        );
    }
}

#[test]
fn failed_copy_falls_back_to_the_kernel() {
    // No output planes (av_samples_alloc failed): FFmpeg decides, as before.
    let mut rs = Resampler::create(
        Kernel {
            result: -22,
            copy_fails: true,
            ..Kernel::default()
        },
        stereo(8),
        stereo(8),
    )
    .unwrap();
    let mut offset = 123;
    assert_eq!(rs.resample((), 480, &mut offset), None);
    assert_eq!(offset, 0);
    assert!(rs.host.calls.contains(&"copy 480".into()));
    assert!(rs.host.calls.contains(&"convert 480 480".into()));
    assert!(rs.host.calls.contains(&"log Convert(-22)".into()));
    assert_eq!(
        rs.host
            .calls
            .iter()
            .filter(|c| c.starts_with("resize"))
            .count(),
        1
    );
}

// Sample assertions from the prerequisite C characterization, through a checked
// frontend to the production core/adapter. The dependency double supplies only
// deterministic kernels here; unchanged Tier 2 checks real FFmpeg fidelity.
use obs_media_io::ffi::audio_resampler::CheckedResampler;
fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}
fn shorts(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}
fn read_floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_ne_bytes(*b))
        .collect()
}
#[test]
fn c_unknown_format_is_s16_samples() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let integers = [-32768, -16384, 0, 8192, 32767];
    let values = [-1.0, -0.5, 0.0, 0.25, 32767.0 / 32768.0];
    for direction in 0..2 {
        let (src, dst, input, expected) = if direction == 0 {
            (0, 4, shorts(&integers), floats(&values))
        } else {
            (4, 0, floats(&values), shorts(&integers))
        };
        let mut rs = CheckedResampler::create(info(48000, dst, 1), info(48000, src, 1)).unwrap();
        let (count, offset, out) = rs.resample(&[input], 5).unwrap();
        assert_eq!(count, 5);
        assert_eq!(offset, 0);
        assert_eq!(out, vec![expected]);
    }
}
#[test]
fn c_planar_to_packed_and_buffer_growth_samples() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let left: Vec<f32> = (0u16..1024).map(|i| f32::from(i) / 1024.0).collect();
    let right: Vec<f32> = left.iter().map(|v| -v).collect();
    let mut rs = CheckedResampler::create(stereo(4), stereo(8)).unwrap();
    for frames in [16u32, 1024, 32, 1024] {
        rs.set_error(0);
        let (count, offset, out) = rs
            .resample(&[floats(&left), floats(&right)], frames)
            .unwrap();
        assert_eq!(count, frames);
        assert_eq!(offset, 0);
        assert_eq!(out.len(), 1);
        let packed = read_floats(&out[0]);
        for i in 0..usize::try_from(frames).unwrap() {
            assert_eq!(packed[2 * i], left[i]);
            assert_eq!(packed[2 * i + 1], right[i]);
        }
    }
}
#[test]
fn c_packed_to_planar_samples() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let packed = [0.25, -0.5, 0.75, -1.0, 0.0, 1.0];
    let mut rs = CheckedResampler::create(stereo(8), stereo(4)).unwrap();
    let (frames, offset, out) = rs.resample(&[floats(&packed)], 3).unwrap();
    assert_eq!(frames, 3);
    assert_eq!(offset, 0);
    assert_eq!(out.len(), 2);
    assert_eq!(read_floats(&out[0]), vec![0.25, 0.75, 0.0]);
    assert_eq!(read_floats(&out[1]), vec![-0.5, -1.0, 1.0]);
}
#[test]
fn c_mono_upmix_samples() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mono = [-1.0, -0.5, 0.0, 0.25, 1.0];
    let mut rs = CheckedResampler::create(stereo(8), info(48000, 4, 1)).unwrap();
    let (frames, offset, out) = rs.resample(&[floats(&mono)], 5).unwrap();
    assert_eq!(frames, 5);
    assert_eq!(offset, 0);
    assert_eq!(out, vec![floats(&mono); 2]);
}
#[test]
fn c_rate_conversion_delay_samples() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rs = CheckedResampler::create(info(24000, 4, 1), info(48000, 4, 1)).unwrap();
    let mut total = 0;
    for call in 0..100 {
        let (frames, offset, out) = rs.resample(&[floats(&[0.25; 480])], 480).unwrap();
        assert!(frames > 0 && frames <= 240);
        assert_eq!(out.len(), 1);
        if call == 0 {
            assert_eq!(offset, 0)
        } else {
            assert!(offset > 0 && offset < 2_000_000)
        }
        assert!(read_floats(&out[0]).iter().all(|&v| v > 0.249 && v < 0.251));
        total += frames;
    }
    assert!((24000 - 64..24000).contains(&total));
}

fn ints(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}
#[test]
fn c_same_format_copies_samples_exactly() {
    // The adapter's pass-through copy (#6571): every bit of every plane, for
    // packed and planar layouts. The FFmpeg double converts 32-bit integers
    // through float, so only a copy keeps these exact.
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let left = [i32::MAX, i32::MIN, 0x0123_4567, -7, 1];
    let right = [-1, 0x7654_3210, i32::MIN + 1, 3, 0];
    let packed: Vec<i32> = left
        .iter()
        .zip(&right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    let mut rs = CheckedResampler::create(stereo(3), stereo(3)).unwrap();
    assert_eq!(
        rs.resample(&[ints(&packed)], 5).unwrap(),
        (5, 0, vec![ints(&packed)])
    );
    let mut rs = CheckedResampler::create(stereo(7), stereo(7)).unwrap();
    assert_eq!(
        rs.resample(&[ints(&left), ints(&right)], 5).unwrap(),
        (5, 0, vec![ints(&left), ints(&right)])
    );
    let surround: Vec<Vec<u8>> = (0u8..6)
        .map(|c| {
            (0..1024u32)
                .flat_map(|i| (i * 6 + u32::from(c)).to_ne_bytes())
                .collect()
        })
        .collect();
    let mut rs = CheckedResampler::create(info(44100, 8, 6), info(44100, 8, 6)).unwrap();
    for frames in [1024u32, 16, 1024] {
        let (count, offset, out) = rs.resample(&surround, frames).unwrap();
        assert_eq!((count, offset), (frames, 0));
        let bytes = usize::try_from(frames).unwrap() * 4;
        let expected: Vec<Vec<u8>> = surround.iter().map(|p| p[..bytes].to_vec()).collect();
        assert_eq!(out, expected);
    }
}

pub(super) static KERNEL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn dependency_double_integer_saturation_is_defined() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut rs = CheckedResampler::create(info(48000, 2, 1), info(48000, 4, 1)).unwrap();
    let input = floats(&[f32::NEG_INFINITY, -1.0, 1.0, f32::INFINITY, f32::NAN]);
    let (_, _, output) = rs.resample(&[input], 5).unwrap();
    assert_eq!(
        output,
        vec![shorts(&[i16::MIN, i16::MIN, i16::MAX, i16::MAX, 0])]
    );
}

#[test]
fn c_invalid_sample_rate() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert!(CheckedResampler::create(info(0, 4, 2), stereo(4)).is_none());
    assert!(CheckedResampler::create(stereo(4), info(0, 4, 2)).is_none());
}
