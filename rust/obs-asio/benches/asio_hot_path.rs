//! Microbenchmarks comparing `obs-asio`'s SIMD format conversion, cache-line-padded
//! SPSC ring bank, single-pass output rendering, and active-channel masking against
//! upstream `plugins/win-asio/`'s scalar double-precision baseline.

use core::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use obs_asio::clock_pll::AsioClockPll;
use obs_asio::{
    AsioDeviceBank, AsioSampleFormat, convert_from_float, convert_to_float,
    read_contiguous_fifo_into_asio_buffer, read_fifo_into_asio_buffer,
};
use obs_audio_monitoring::contiguous_ring::ContiguousSpscFifo;
use obs_audio_monitoring::spsc_fifo::SpscFifo;

fn upstream_scalar_int32_to_float(src: &[u8], dst: &mut [f32]) {
    let g32 = 1.0f64 / 0x7FFF_FFFF as f64;
    for (&chunk, out) in src.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
        let v = i32::from_le_bytes(chunk);
        *out = (f64::from(v) * g32) as f32;
    }
}

fn upstream_scalar_float_to_int32(src: &[f32], dst: &mut [u8]) {
    let max32 = 0x7FFF_FFFF as f64;
    for (&s, chunk) in src.iter().zip(dst.as_chunks_mut::<4>().0.iter_mut()) {
        let v = (f64::from(s) * max32).clamp(-max32, max32) as i32;
        *chunk = v.to_le_bytes();
    }
}

fn upstream_scalar_int16_to_float(src: &[u8], dst: &mut [f32]) {
    let g16 = 1.0f64 / 32_768.0;
    for (&chunk, out) in src.as_chunks::<2>().0.iter().zip(dst.iter_mut()) {
        let v = i16::from_le_bytes(chunk);
        *out = (f64::from(v) * g16) as f32;
    }
}

fn bench_format_conversion(c: &mut Criterion) {
    let mut group = c.benchmark_group("asio_format_convert");
    for frames in [32usize, 64, 128, 256] {
        let raw32: Vec<u8> = (0..frames as i32)
            .flat_map(|i| (i.wrapping_mul(16_777_216)).to_le_bytes())
            .collect();
        let raw16: Vec<u8> = (0..frames as i16)
            .flat_map(|i| (i.wrapping_mul(128)).to_le_bytes())
            .collect();
        let floats: Vec<f32> = (0..frames)
            .map(|i| ((i as f32) / (frames as f32)) * 2.0 - 1.0)
            .collect();
        let mut dst_f = vec![0.0f32; frames];
        let mut dst_b = vec![0u8; frames * 4];

        group.bench_with_input(
            BenchmarkId::new("int32_to_f32_rust_simd", frames),
            &frames,
            |b, _| {
                b.iter(|| {
                    convert_to_float(
                        AsioSampleFormat::Int32Lsb,
                        black_box(&raw32),
                        black_box(&mut dst_f),
                    )
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new("int32_to_f32_scalar_ref", frames),
            &frames,
            |b, _| {
                b.iter(|| upstream_scalar_int32_to_float(black_box(&raw32), black_box(&mut dst_f)));
            },
        );
        group.bench_with_input(
            BenchmarkId::new("f32_to_int32_rust_simd", frames),
            &frames,
            |b, _| {
                b.iter(|| {
                    convert_from_float(
                        AsioSampleFormat::Int32Lsb,
                        black_box(&floats),
                        black_box(&mut dst_b),
                    )
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new("f32_to_int32_scalar_ref", frames),
            &frames,
            |b, _| {
                b.iter(|| {
                    upstream_scalar_float_to_int32(black_box(&floats), black_box(&mut dst_b))
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new("int16_to_f32_rust_simd", frames),
            &frames,
            |b, _| {
                b.iter(|| {
                    convert_to_float(
                        AsioSampleFormat::Int16Lsb,
                        black_box(&raw16),
                        black_box(&mut dst_f),
                    )
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new("int16_to_f32_scalar_ref", frames),
            &frames,
            |b, _| {
                b.iter(|| upstream_scalar_int16_to_float(black_box(&raw16), black_box(&mut dst_f)));
            },
        );
    }
    group.finish();
}

fn bench_multichannel_callback(c: &mut Criterion) {
    let mut group = c.benchmark_group("asio_rt_callback");
    for (channels, frames) in [(2usize, 64usize), (8, 64), (32, 64), (32, 256)] {
        let raw_inputs: Vec<Vec<u8>> = (0..channels).map(|_| vec![0x12u8; frames * 4]).collect();
        let mut float_inputs: Vec<Vec<f32>> = (0..channels).map(|_| vec![0.0f32; frames]).collect();
        let bank = AsioDeviceBank::new(channels, frames).expect("valid bank");
        let audio: Vec<f32> = (0..frames).map(|i| (i as f32) * 0.001).collect();
        let mut hw_out = vec![0u8; frames * 4];
        // Active mask routes 2 stereo channels out of `channels` hardware inputs.
        let active_mask: u64 = 0b11;

        group.bench_with_input(
            BenchmarkId::new(format!("rust_masked_2_of_{channels}ch"), frames),
            &frames,
            |b, &n| {
                b.iter(|| {
                    for ch in 0..channels {
                        if ((active_mask >> ch) & 1) != 0 {
                            convert_to_float(
                                AsioSampleFormat::Int32Lsb,
                                black_box(&raw_inputs[ch]),
                                &mut float_inputs[ch],
                            );
                        }
                    }
                    bank.write_output(0, black_box(&audio));
                    bank.render_output_channel(
                        0,
                        AsioSampleFormat::Int32Lsb,
                        black_box(&mut hw_out),
                        n,
                    );
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new(format!("upstream_all_{channels}ch_scalar"), frames),
            &frames,
            |b, &n| {
                let mut scratch = vec![0.0f32; n];
                b.iter(|| {
                    for ch in 0..channels {
                        upstream_scalar_int32_to_float(
                            black_box(&raw_inputs[ch]),
                            &mut float_inputs[ch],
                        );
                    }
                    // Simulate upstream two-pass FIFO -> scratch -> format_convert_from_float.
                    scratch.copy_from_slice(black_box(&audio));
                    upstream_scalar_float_to_int32(&scratch, black_box(&mut hw_out));
                });
            },
        );
    }
    group.finish();
}

fn bench_mirrored_ring_vs_spsc_and_pll(c: &mut Criterion) {
    let mut group = c.benchmark_group("zero_copy_ring_and_pll");
    for frames in [64usize, 256] {
        let audio: Vec<f32> = (0..frames).map(|i| (i as f32) * 0.001).collect();
        let mut hw_out = vec![0u8; frames * 4];

        let mirrored = ContiguousSpscFifo::new(frames * 8).expect("valid mirrored ring");
        let spsc = SpscFifo::new(frames * 8).expect("valid spsc ring");

        group.bench_with_input(
            BenchmarkId::new("float32_render_mirrored_vm", frames),
            &frames,
            |b, &n| {
                b.iter(|| {
                    mirrored.write(black_box(&audio));
                    read_contiguous_fifo_into_asio_buffer(
                        &mirrored,
                        AsioSampleFormat::Float32Lsb,
                        black_box(&mut hw_out),
                        n,
                    );
                });
            },
        );
        group.bench_with_input(
            BenchmarkId::new("float32_render_spsc_batched", frames),
            &frames,
            |b, &n| {
                b.iter(|| {
                    spsc.write(black_box(&audio));
                    read_fifo_into_asio_buffer(
                        &spsc,
                        AsioSampleFormat::Float32Lsb,
                        black_box(&mut hw_out),
                        n,
                    );
                });
            },
        );
    }

    let mut pll = AsioClockPll::new(48_000.0);
    let mut sample_pos = 0u64;
    let mut host_ns = 1_000_000_000u64;
    group.bench_function("asio_clock_pll_update", |b| {
        b.iter(|| {
            sample_pos = sample_pos.wrapping_add(64);
            host_ns = host_ns.wrapping_add(1_333_333);
            black_box(pll.update(black_box(sample_pos), black_box(host_ns), None))
        });
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_format_conversion,
    bench_multichannel_callback,
    bench_mirrored_ring_vs_spsc_and_pll
);
criterion_main!(benches);
