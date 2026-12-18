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
    direct_fails: bool,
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
    fn convert_direct(&mut self, _: &(), frames: i32) -> bool {
        self.calls.push(format!("direct {frames}"));
        !self.direct_fails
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
        (stereo(2), stereo(8)),                 // float -> int (stays on FFmpeg)
        (stereo(6), stereo(8)),                 // float -> int planar (stays on FFmpeg)
        (stereo(3), stereo(2)),                 // cross-width int -> int (stays on FFmpeg)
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
            !rs.host
                .calls
                .iter()
                .any(|c| c.starts_with("copy") || c.starts_with("direct")),
            "{dst:?} {src:?}"
        );
        assert!(
            rs.host.calls.iter().any(|c| c.starts_with("convert")),
            "{dst:?} {src:?}"
        );
    }
}

#[test]
fn same_rate_format_conversion_bypasses_the_kernel() {
    // Same rate and known speaker layout, supported format conversion,
    // compensation not engaged: convert directly without FFmpeg (#6571).
    let pairs = [
        (2, 8, 8), // S16 -> FLTP
        (3, 8, 8), // S32 -> FLTP
        (1, 8, 8), // U8  -> FLTP
        (4, 8, 8), // FLT -> FLTP
        (6, 8, 8), // S16P -> FLTP
        (7, 8, 8), // S32P -> FLTP
        (5, 8, 8), // U8P -> FLTP
        (8, 4, 3), // FLTP -> FLT
        (2, 4, 3), // S16 -> FLT
        (3, 4, 3), // S32 -> FLT
        (1, 4, 3), // U8  -> FLT
        (6, 4, 3), // S16P -> FLT
        (7, 4, 3), // S32P -> FLT
        (5, 4, 3), // U8P -> FLT
        (2, 6, 6), // S16 -> S16P
        (6, 2, 1), // S16P -> S16
        (3, 7, 7), // S32 -> S32P
        (7, 3, 2), // S32P -> S32
        (1, 5, 5), // U8 -> U8P
        (5, 1, 0), // U8P -> U8
    ];
    for (src_fmt, dst_fmt, ffmpeg_dst) in pairs {
        let mut rs = Resampler::create(
            Kernel {
                result: -99,
                ..Kernel::default()
            },
            stereo(dst_fmt),
            stereo(src_fmt),
        )
        .unwrap();
        for frames in [16u32, 1024, 32, 1024] {
            let mut offset = u64::MAX;
            assert_eq!(
                rs.resample((), frames, &mut offset),
                Some(frames),
                "{src_fmt}->{dst_fmt}"
            );
            assert_eq!(offset, 0);
        }
        assert_eq!(
            kernel_calls(&rs.host.calls),
            Vec::<&str>::new(),
            "{src_fmt}->{dst_fmt}"
        );
        assert_eq!(
            rs.host
                .calls
                .iter()
                .filter(|c| c.starts_with("resize") || c.starts_with("direct"))
                .collect::<Vec<_>>(),
            vec![
                &format!("resize 2 16 {ffmpeg_dst}"),
                "direct 16",
                &format!("resize 2 1024 {ffmpeg_dst}"),
                "direct 1024",
                "direct 32",
                "direct 1024",
            ],
            "{src_fmt}->{dst_fmt}"
        );
    }
}

#[test]
fn format_conversion_ends_when_compensation_engages() {
    let mut rs = Resampler::create(
        Kernel {
            result: 480,
            ..Kernel::default()
        },
        stereo(8),
        stereo(2),
    )
    .unwrap();
    let mut offset = u64::MAX;
    rs.set_error(0);
    assert_eq!(rs.resample((), 480, &mut offset), Some(480));
    assert!(rs.compensation.enabled && !rs.compensation.engaged);
    assert_eq!(kernel_calls(&rs.host.calls), Vec::<&str>::new());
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
            .filter(|c| c.starts_with("direct"))
            .count(),
        1
    );
    assert_eq!(rs.compensation.input_samples, 960);
    assert_eq!(rs.compensation.output_samples, 960);
}

#[test]
fn failed_direct_convert_falls_back_to_the_kernel() {
    let mut rs = Resampler::create(
        Kernel {
            result: -22,
            direct_fails: true,
            ..Kernel::default()
        },
        stereo(8),
        stereo(2),
    )
    .unwrap();
    let mut offset = 123;
    assert_eq!(rs.resample((), 480, &mut offset), None);
    assert_eq!(offset, 0);
    assert!(rs.host.calls.contains(&"direct 480".into()));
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

#[test]
fn c_direct_convert_exhaustive_i16_and_edges() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Exhaustive i16 domain (-32768..=32767) -> FLTP mono (all 65536 values).
    let all_i16: Vec<i16> = (i16::MIN..=i16::MAX).collect();
    let expected_all_f32: Vec<u32> = all_i16
        .iter()
        .map(|&v| (f32::from(v) * (1.0f32 / 32768.0f32)).to_bits())
        .collect();
    let mut rs = CheckedResampler::create(info(48000, 8, 1), info(48000, 2, 1)).unwrap();
    let (count, offset, out) = rs.resample(&[shorts(&all_i16)], 65536).unwrap();
    assert_eq!((count, offset, out.len()), (65536, 0, 1));
    let actual_bits: Vec<u32> = read_floats(&out[0]).iter().map(|v| v.to_bits()).collect();
    assert_eq!(actual_bits, expected_all_f32);

    // Stereo S16 -> FLTP covering all 65536 values across L/R (32768 frames).
    let mut rs = CheckedResampler::create(stereo(8), stereo(2)).unwrap();
    let (count, offset, out) = rs.resample(&[shorts(&all_i16)], 32768).unwrap();
    assert_eq!((count, offset, out.len()), (32768, 0, 2));
    for ch in 0..2 {
        let got: Vec<u32> = read_floats(&out[ch]).iter().map(|v| v.to_bits()).collect();
        let want: Vec<u32> = (0..32768).map(|i| expected_all_f32[i * 2 + ch]).collect();
        assert_eq!(got, want, "stereo S16->FLTP ch {ch}");
    }

    // S32 edges -> FLTP (stereo) and S32P -> FLTP (stereo).
    let i32_edges = [
        i32::MIN,
        i32::MIN + 1,
        i32::MIN + 128,
        i32::MAX,
        i32::MAX - 1,
        i32::MAX - 64,
        0,
        1,
        -1,
        (1 << 24) - 1,
        1 << 24,
        (1 << 24) + 1,
        -((1 << 24) + 1),
        0x7654_3210,
        -0x7654_3210,
        0x0123_4567,
        0x7fff_ff80,
        0x7fff_ff7f,
    ];
    let frames_s32 = u32::try_from(i32_edges.len() / 2).unwrap();
    let mut rs = CheckedResampler::create(stereo(8), stereo(3)).unwrap();
    let (count, offset, out) = rs.resample(&[ints(&i32_edges)], frames_s32).unwrap();
    assert_eq!((count, offset, out.len()), (frames_s32, 0, 2));
    for ch in 0..2 {
        let got: Vec<u32> = read_floats(&out[ch]).iter().map(|v| v.to_bits()).collect();
        #[allow(clippy::as_conversions)]
        let want: Vec<u32> = (0..usize::try_from(frames_s32).unwrap())
            .map(|i| (i32_edges[i * 2 + ch] as f32 * (1.0f32 / 2_147_483_648.0f32)).to_bits())
            .collect();
        assert_eq!(got, want, "stereo S32->FLTP ch {ch}");
    }
}

#[test]
fn c_direct_convert_u8_f32_specials_and_s32_lossless() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Exhaustive U8 (0..=255) -> FLTP mono.
    let all_u8: Vec<u8> = (0u8..=255).collect();
    let mut rs = CheckedResampler::create(info(48000, 8, 1), info(48000, 1, 1)).unwrap();
    let (count, offset, out) = rs.resample(std::slice::from_ref(&all_u8), 256).unwrap();
    assert_eq!((count, offset, out.len()), (256, 0, 1));
    let got: Vec<u32> = read_floats(&out[0]).iter().map(|v| v.to_bits()).collect();
    let want: Vec<u32> = all_u8
        .iter()
        .map(|&v| ((f32::from(v) - 128.0f32) * (1.0f32 / 128.0f32)).to_bits())
        .collect();
    assert_eq!(got, want);

    // Special f32 bit patterns (-0.0, subnormals, inf, NaN) preserved bit-for-bit
    // across FLT -> FLTP and FLTP -> FLT (stereo & 8ch).
    let special_bits: [u32; 16] = [
        0x0000_0000,
        0x8000_0000,
        0x0000_0001,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0001,
        0x3f80_0000,
        0xbf80_0000,
        0x3e80_0000,
        0xbe80_0000,
        0x3f00_0000,
        0xbf00_0000,
        0x0080_0000,
        0x7f7f_ffff,
        0x7fc0_1234,
        0xffc0_5678,
    ];
    let special_bytes: Vec<u8> = special_bits.iter().flat_map(|b| b.to_ne_bytes()).collect();
    let mut rs = CheckedResampler::create(info(48000, 8, 8), info(48000, 4, 8)).unwrap();
    let (count, offset, out) = rs
        .resample(std::slice::from_ref(&special_bytes), 2)
        .unwrap();
    assert_eq!((count, offset, out.len()), (2, 0, 8));
    for ch in 0..8 {
        let got: Vec<u32> = out[ch]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_ne_bytes(*b))
            .collect();
        assert_eq!(
            got,
            vec![special_bits[ch], special_bits[8 + ch]],
            "8ch FLT->FLTP ch {ch}"
        );
    }
    let mut rs_back = CheckedResampler::create(info(48000, 4, 8), info(48000, 8, 8)).unwrap();
    let (count, offset, packed_back) = rs_back.resample(&out, 2).unwrap();
    assert_eq!((count, offset, packed_back.len()), (2, 0, 1));
    assert_eq!(packed_back[0], special_bytes);

    // S32 -> S32P preserves every bit (the FFmpeg test double converts through
    // f32 and truncates 0x76543210 to 0x76543200, so only direct conversion passes).
    let left = [
        i32::MAX,
        i32::MIN,
        0x0123_4567,
        -7,
        1,
        0x7654_3210,
        -0x1234_5678,
    ];
    let right = [
        -1,
        0x7654_3210,
        i32::MIN + 1,
        3,
        0,
        0x0bad_f00d,
        i32::MAX - 3,
    ];
    let packed: Vec<i32> = left
        .iter()
        .zip(&right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    let mut rs = CheckedResampler::create(stereo(7), stereo(3)).unwrap();
    assert_eq!(
        rs.resample(&[ints(&packed)], 7).unwrap(),
        (7, 0, vec![ints(&left), ints(&right)])
    );
    let mut rs_rev = CheckedResampler::create(stereo(3), stereo(7)).unwrap();
    assert_eq!(
        rs_rev.resample(&[ints(&left), ints(&right)], 7).unwrap(),
        (7, 0, vec![ints(&packed)])
    );
}

#[test]
fn c_direct_convert_odd_lengths_and_all_layouts() {
    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let layouts = [
        (1i32, 1usize),
        (2, 2),
        (3, 3),
        (4, 4),
        (5, 5),
        (6, 6),
        (8, 8),
    ];
    let lengths = [1u32, 7, 8, 9, 15, 16, 63, 64, 128, 1024];

    // Verify S16->FLTP, S32->FLTP, FLT->FLTP, FLTP->FLT, S16P->FLTP, S32P->FLTP across
    // all 7 layouts and odd/SIMD-boundary lengths (plus 0-frame after allocation).
    for &(layout, chs) in &layouts {
        let mut rs_s16 =
            CheckedResampler::create(info(48000, 8, layout), info(48000, 2, layout)).unwrap();
        let mut rs_f32 =
            CheckedResampler::create(info(48000, 8, layout), info(48000, 4, layout)).unwrap();
        let mut rs_inter =
            CheckedResampler::create(info(48000, 4, layout), info(48000, 8, layout)).unwrap();

        for &len in &lengths {
            let n = usize::try_from(len).unwrap();
            let s16_in: Vec<i16> = (0..n * chs)
                .map(|i| i16::try_from(((i * 97 + 13) % 65536) as i32 - 32768).unwrap())
                .collect();
            let (count, offset, out) = rs_s16.resample(&[shorts(&s16_in)], len).unwrap();
            assert_eq!((count, offset, out.len()), (len, 0, chs));
            for ch in 0..chs {
                let got = read_floats(&out[ch]);
                for f in 0..n {
                    let want = f32::from(s16_in[f * chs + ch]) * (1.0f32 / 32768.0f32);
                    assert_eq!(
                        got[f].to_bits(),
                        want.to_bits(),
                        "S16->FLTP chs={chs} len={len} f={f} ch={ch}"
                    );
                }
            }

            let f32_in: Vec<f32> = (0..n * chs)
                .map(|i| ((i % 257) as f32 - 128.0) / 128.0)
                .collect();
            let (count, offset, planar) = rs_f32.resample(&[floats(&f32_in)], len).unwrap();
            assert_eq!((count, offset, planar.len()), (len, 0, chs));
            for ch in 0..chs {
                let got = read_floats(&planar[ch]);
                for f in 0..n {
                    assert_eq!(got[f].to_bits(), f32_in[f * chs + ch].to_bits());
                }
            }
            let (count, offset, packed) = rs_inter.resample(&planar, len).unwrap();
            assert_eq!((count, offset, packed.len()), (len, 0, 1));
            assert_eq!(packed[0], floats(&f32_in));
        }

        // Zero-frame packet after allocation must succeed with 0 frames and 0 offset.
        let (count, offset, out) = rs_s16.resample(&[Vec::new()], 0).unwrap();
        assert_eq!((count, offset, out.len()), (0, 0, chs));
        assert!(out.iter().all(Vec::is_empty));
    }
}

#[test]
fn portable_audio_convert_matches_checked_resampler() {
    use obs_media_io::audio_convert::{convert_direct, direct_op};
    use obs_media_io::audio_io::{
        audio_format_from_c, audio_planes, audio_size, speaker_layout_from_c,
    };

    let _lock = KERNEL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pairs = [
        (2, 8),
        (3, 8),
        (1, 8),
        (4, 8),
        (6, 8),
        (7, 8),
        (5, 8),
        (8, 4),
        (2, 4),
        (3, 4),
        (1, 4),
        (6, 4),
        (7, 4),
        (5, 4),
        (2, 6),
        (6, 2),
        (3, 7),
        (7, 3),
        (1, 5),
        (5, 1),
    ];
    let layouts = [(1i32, 1u32), (2, 2), (3, 3), (6, 6), (8, 8)];
    let lengths = [1u32, 7, 8, 9, 15, 16, 63, 64, 128];

    for &(src_c, dst_c) in &pairs {
        let src_fmt = audio_format_from_c(src_c).unwrap();
        let dst_fmt = audio_format_from_c(dst_c).unwrap();
        for &(layout_c, chs) in &layouts {
            let layout = speaker_layout_from_c(layout_c).unwrap();
            let op = direct_op(src_fmt, dst_fmt, chs).unwrap();
            let src_planes = audio_planes(src_fmt, layout);
            let dst_planes = audio_planes(dst_fmt, layout);
            let mut rs = CheckedResampler::create(
                info(48000, dst_c, layout_c),
                info(48000, src_c, layout_c),
            )
            .unwrap();

            for &len in &lengths {
                let src_bytes = audio_size(src_fmt, layout, len);
                let dst_bytes = audio_size(dst_fmt, layout, len);
                let input: Vec<Vec<u8>> = (0..src_planes)
                    .map(|p| {
                        (0..src_bytes)
                            .map(|i| {
                                u8::try_from(
                                    (i * 37 + p * 13 + usize::try_from(len).unwrap()) & 0xff,
                                )
                                .unwrap()
                            })
                            .collect()
                    })
                    .collect();

                let (count, offset, avx_out) = rs.resample(&input, len).unwrap();
                assert_eq!((count, offset), (len, 0));

                let in_refs: Vec<&[u8]> = input.iter().map(Vec::as_slice).collect();
                let mut portable_out: Vec<Vec<u8>> = vec![vec![0u8; dst_bytes]; dst_planes];
                let mut out_refs: Vec<&mut [u8]> =
                    portable_out.iter_mut().map(Vec::as_mut_slice).collect();
                convert_direct(
                    op,
                    usize::try_from(chs).unwrap(),
                    usize::try_from(len).unwrap(),
                    &in_refs,
                    &mut out_refs,
                );
                assert_eq!(
                    portable_out, avx_out,
                    "portable vs CheckedResampler mismatch: {src_fmt:?}->{dst_fmt:?} chs={chs} len={len}"
                );
            }
        }
    }
}
