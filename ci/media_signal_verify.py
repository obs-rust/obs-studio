#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy==2.3.4", "av==16.0.1"]
# ///
"""Shared audio, video, A/V sync, and container packet verifier and fixture generator (#8118, #8159).

Usage:
    uv run --no-project --script ci/media_signal_verify.py audio <input> [options]
    uv run --no-project --script ci/media_signal_verify.py video <input> [options]
    uv run --no-project --script ci/media_signal_verify.py av-sync <input> [options]
    uv run --no-project --script ci/media_signal_verify.py container <input> [options]
    uv run --no-project --script ci/media_signal_verify.py generate audio|video|av-sync|container <out> [options]
    uv run --no-project --script ci/media_signal_verify.py batch <manifest.json | ->

Prints a JSON report to stdout and exits 0 when every check passes or 1 when
any check fails (with specific diagnostic messages in `failures`).
"""
from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import wave
import zlib
from fractions import Fraction
from pathlib import Path

import av
import numpy as np

# 8 standard 100% calibration bars: White, Yellow, Cyan, Green, Magenta, Red, Blue, Black.
COLOR_BARS_RGB: tuple[tuple[str, tuple[int, int, int]], ...] = (
    ("white", (255, 255, 255)),
    ("yellow", (255, 255, 0)),
    ("cyan", (0, 255, 255)),
    ("green", (0, 255, 0)),
    ("magenta", (255, 0, 255)),
    ("red", (255, 0, 0)),
    ("blue", (0, 0, 255)),
    ("black", (0, 0, 0)),
)

BARCODE_HEIGHT = 16
BARCODE_BITS = 20  # 16-bit frame index + 4-bit CRC-4
DEFAULT_SYNC_EVENTS = (0.40, 1.00, 1.80, 2.40, 3.30, 4.20, 5.20, 6.00, 7.10, 8.00, 9.20, 10.10)

# ITU-T H.273 / FFmpeg AVColor* mappings.
COLOR_SPACE_MAP = {
    0: "rgb",
    1: "bt709",
    2: "unspecified",
    4: "fcc",
    5: "bt601",
    6: "bt601",
    7: "smpte240m",
    9: "bt2020",
}
COLOR_SPACE_CODE = {"bt709": 1, "bt601": 6, "smpte170m": 6, "bt470bg": 5}
COLOR_RANGE_MAP = {0: "unspecified", 1: "limited", 2: "full"}
COLOR_RANGE_CODE = {"limited": 1, "tv": 1, "mpeg": 1, "full": 2, "pc": 2, "jpeg": 2}
COLOR_PRIMARIES_MAP = {1: "bt709", 2: "unspecified", 5: "bt601", 6: "bt601", 9: "bt2020"}
COLOR_TRC_MAP = {1: "bt709", 2: "unspecified", 6: "bt601", 13: "srgb", 16: "pq", 18: "hlg"}
LUMA_COEFFS = {
    "bt709": (0.2126, 0.7152, 0.0722),
    "bt601": (0.2990, 0.5870, 0.1140),
}


def _norm_space(name: str) -> str:
    low = name.lower()
    if low in ("smpte170m", "bt470bg", "bt601"):
        return "bt601"
    return low


def _norm_range(name: str) -> str:
    low = name.lower()
    if low in ("tv", "mpeg", "limited"):
        return "limited"
    if low in ("pc", "jpeg", "full"):
        return "full"
    return low


def crc4_frame_index(index: int) -> int:
    """4-bit CRC (poly x^4+x+1, init=0xF, xorout=0x5) over a 16-bit frame index."""
    reg = 0xF
    for shift in range(15, -1, -1):
        bit = (index >> shift) & 1
        top = (reg >> 3) & 1
        reg = ((reg << 1) & 0xF) | bit
        if top:
            reg ^= 0x3
    for _ in range(4):
        top = (reg >> 3) & 1
        reg = (reg << 1) & 0xF
        if top:
            reg ^= 0x3
    return (reg ^ 0x5) & 0xF


def rgb_to_yuv_scalar(r: int, g: int, b: int, space: str, color_range: str) -> tuple[int, int, int]:
    """Convert 8-bit RGB to 8-bit YUV for BT.709/BT.601 and limited/full range."""
    kr, kg, kb = LUMA_COEFFS[_norm_space(space)]
    rn, gn, bn = r / 255.0, g / 255.0, b / 255.0
    ey = kr * rn + kg * gn + kb * bn
    ecb = 0.5 * (bn - ey) / (1.0 - kb)
    ecr = 0.5 * (rn - ey) / (1.0 - kr)
    if _norm_range(color_range) == "limited":
        y = int(round(16.0 + 219.0 * ey))
        u = int(round(128.0 + 224.0 * ecb))
        v = int(round(128.0 + 224.0 * ecr))
    else:
        y = int(round(255.0 * ey))
        u = int(round(128.0 + 255.0 * ecb))
        v = int(round(128.0 + 255.0 * ecr))
    return (max(0, min(255, y)), max(0, min(255, u)), max(0, min(255, v)))


def yuv_to_rgb_scalar(y: float, u: float, v: float, space: str, color_range: str) -> tuple[float, float, float]:
    """Inverse of rgb_to_yuv_scalar for ROI accuracy checks."""
    kr, kg, kb = LUMA_COEFFS[_norm_space(space)]
    if _norm_range(color_range) == "limited":
        ey = (y - 16.0) / 219.0
        ecb = (u - 128.0) / 224.0
        ecr = (v - 128.0) / 224.0
    else:
        ey = y / 255.0
        ecb = (u - 128.0) / 255.0
        ecr = (v - 128.0) / 255.0
    rn = ey + 2.0 * (1.0 - kr) * ecr
    bn = ey + 2.0 * (1.0 - kb) * ecb
    gn = (ey - kr * rn - kb * bn) / kg
    return (
        max(0.0, min(255.0, rn * 255.0)),
        max(0.0, min(255.0, gn * 255.0)),
        max(0.0, min(255.0, bn * 255.0)),
    )


def rgb_array_to_yuv420(rgb: np.ndarray, space: str, color_range: str) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Convert an HxWx3 uint8 RGB array to Y, U, V uint8 planes (4:2:0)."""
    kr, kg, kb = LUMA_COEFFS[_norm_space(space)]
    rf = rgb[:, :, 0].astype(np.float64) / 255.0
    gf = rgb[:, :, 1].astype(np.float64) / 255.0
    bf = rgb[:, :, 2].astype(np.float64) / 255.0
    ey = kr * rf + kg * gf + kb * bf
    ecb = 0.5 * (bf - ey) / (1.0 - kb)
    ecr = 0.5 * (rf - ey) / (1.0 - kr)
    if _norm_range(color_range) == "limited":
        y = np.clip(np.rint(16.0 + 219.0 * ey), 0, 255).astype(np.uint8)
        u_full = np.clip(np.rint(128.0 + 224.0 * ecb), 0, 255)
        v_full = np.clip(np.rint(128.0 + 224.0 * ecr), 0, 255)
    else:
        y = np.clip(np.rint(255.0 * ey), 0, 255).astype(np.uint8)
        u_full = np.clip(np.rint(128.0 + 255.0 * ecb), 0, 255)
        v_full = np.clip(np.rint(128.0 + 255.0 * ecr), 0, 255)
    h, w = y.shape
    u = np.rint(u_full[: h - (h % 2), : w - (w % 2)].reshape(h // 2, 2, w // 2, 2).mean(axis=(1, 3))).astype(np.uint8)
    v = np.rint(v_full[: h - (h % 2), : w - (w % 2)].reshape(h // 2, 2, w // 2, 2).mean(axis=(1, 3))).astype(np.uint8)
    return y, u, v


# ---------------------------------------------------------------------------
# Audio loading and verification
# ---------------------------------------------------------------------------


def _load_raw_pcm(path: Path, sample_rate: int, channels: int, sample_fmt: str) -> tuple[np.ndarray, int]:
    raw = path.read_bytes()
    if sample_fmt == "s16le":
        arr = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    elif sample_fmt == "f32le":
        arr = np.frombuffer(raw, dtype="<f4").astype(np.float64)
    else:
        raise ValueError(f"unsupported raw sample format: {sample_fmt}")
    usable = (len(arr) // channels) * channels
    return arr[:usable].reshape(-1, channels), sample_rate


def _load_wav(path: Path) -> tuple[np.ndarray, int]:
    with wave.open(str(path), "rb") as wav:
        channels = wav.getnchannels()
        width = wav.getsampwidth()
        rate = wav.getframerate()
        raw = wav.readframes(wav.getnframes())
    if width == 2:
        data = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    elif width == 4:
        data = np.frombuffer(raw, dtype="<i4").astype(np.float64) / 2147483648.0
    elif width == 1:
        data = (np.frombuffer(raw, dtype=np.uint8).astype(np.float64) - 128.0) / 128.0
    else:
        raise ValueError(f"unsupported WAV sample width: {width}")
    return data.reshape(-1, channels), rate


def _frame_to_float64(frame: av.AudioFrame) -> np.ndarray:
    arr = frame.to_ndarray()
    dtype = arr.dtype
    if dtype == np.int16:
        flt = arr.astype(np.float64) / 32768.0
    elif dtype == np.int32:
        flt = arr.astype(np.float64) / 2147483648.0
    elif dtype == np.uint8:
        flt = (arr.astype(np.float64) - 128.0) / 128.0
    else:
        flt = arr.astype(np.float64)
    channels = frame.layout.nb_channels
    if frame.format.is_planar:
        return flt.T
    return flt.reshape(-1, channels)


def load_audio(
    path: Path,
    raw_pcm: bool = False,
    sample_rate: int = 48000,
    channels: int = 2,
    sample_fmt: str = "s16le",
) -> tuple[np.ndarray, int]:
    """Load audio as float64 (N, C) in [-1, 1] and sample rate."""
    if raw_pcm:
        return _load_raw_pcm(path, sample_rate, channels, sample_fmt)
    if path.suffix.lower() == ".wav":
        try:
            return _load_wav(path)
        except (wave.Error, ValueError):
            pass
    chunks: list[np.ndarray] = []
    rate = sample_rate
    with av.open(str(path)) as container:
        astream = container.streams.audio[0]
        rate = int(astream.sample_rate or sample_rate)
        for frame in container.decode(astream):
            chunks.append(_frame_to_float64(frame))
    if not chunks:
        raise ValueError(f"no audio frames decoded from {path}")
    return np.concatenate(chunks, axis=0), rate


def _parabolic_peak_hz(mag: np.ndarray, k_peak: int, df: float) -> float:
    if 1 <= k_peak < len(mag) - 1:
        y0 = math.log(float(mag[k_peak - 1]) + 1e-20)
        y1 = math.log(float(mag[k_peak]) + 1e-20)
        y2 = math.log(float(mag[k_peak + 1]) + 1e-20)
        denom = y0 - 2.0 * y1 + y2
        delta = 0.5 * (y0 - y2) / denom if abs(denom) > 1e-12 else 0.0
        delta = max(-0.5, min(0.5, delta))
        return (k_peak + delta) * df
    return k_peak * df


def _band_power(pwr: np.ndarray, df: float, freq_hz: float, half_hz: float = 15.0) -> float:
    k = int(round(freq_hz / df))
    bw = max(3, int(round(half_hz / df)))
    lo = max(1, k - bw)
    hi = min(len(pwr), k + bw + 1)
    return float(np.sum(pwr[lo:hi]))


def _analyze_spectrum(x: np.ndarray, rate: int) -> dict:
    n = len(x)
    df = rate / n
    spec = np.fft.rfft(x * np.hanning(n))
    mag = np.abs(spec)
    pwr = mag * mag
    k_peak = int(np.argmax(mag[1:])) + 1
    measured_hz = _parabolic_peak_hz(mag, k_peak, df)
    bw = min(max(12, int(round(15.0 / df))), max(3, k_peak // 4))
    sig_lo = max(1, k_peak - bw)
    sig_hi = min(len(pwr), k_peak + bw + 1)
    dc_hi = min(sig_lo, max(3, int(round(5.0 / df))))
    p_sig = float(np.sum(pwr[sig_lo:sig_hi]))
    p_total_ac = float(np.sum(pwr[dc_hi:]))
    p_thdn = max(p_total_ac - p_sig, 1e-20)

    harm_mask = np.zeros(len(pwr), dtype=bool)
    bwh = max(4, int(round(5.0 / df)))
    for h in range(2, 11):
        fh = h * measured_hz
        if fh >= rate * 0.5 - 20.0:
            break
        kh = int(round(fh / df))
        harm_mask[max(sig_hi, kh - bwh) : min(len(pwr), kh + bwh + 1)] = True
    p_harm = float(np.sum(pwr[harm_mask]))
    p_noise = max(p_thdn - p_harm, 1e-20)
    return {
        "pwr": pwr,
        "df": df,
        "measured_freq_hz": measured_hz,
        "snr_db": 10.0 * math.log10(max(p_sig, 1e-20) / p_noise),
        "thdn_db": 10.0 * math.log10(p_thdn / max(p_sig, 1e-20)),
    }


def _detect_d2_clicks(x: np.ndarray, rate: int, freq_hz: float, threshold: float) -> tuple[int, float]:
    d2 = np.abs(x[2:] - 2.0 * x[1:-1] + x[:-2])
    amp_est = math.sqrt(2.0) * float(np.sqrt(np.mean(x * x)))
    d2_analytic = max(4.0 * (math.sin(math.pi * max(freq_hz, 10.0) / rate) ** 2) * amp_est, 1e-6)
    norm_d2 = d2 / d2_analytic
    max_norm = float(np.max(norm_d2))
    hits = np.flatnonzero(norm_d2 > threshold)
    if len(hits) == 0:
        return 0, max_norm
    min_gap = max(1, int(0.002 * rate))
    clusters = 1 + int(np.sum(np.diff(hits) > min_gap))
    return clusters, max_norm


def _check_rms_dropouts(x: np.ndarray, rate: int, hop_ms: float, tolerance_db: float) -> dict:
    hop = max(1, int(round(hop_ms * rate / 1000.0)))
    n_win = len(x) // hop
    frames = x[: n_win * hop].reshape(n_win, hop)
    rms = np.sqrt(np.mean(frames * frames, axis=1))
    win_db = 20.0 * np.log10(np.maximum(rms, 1e-10))
    nominal_db = float(np.median(win_db))
    dev = win_db - nominal_db
    worst_idx = int(np.argmax(np.abs(dev)))
    return {
        "nominal_rms_db": round(nominal_db, 2),
        "dropout_windows": int(np.sum(np.abs(dev) > tolerance_db)),
        "worst_rms_dev_db": round(float(dev[worst_idx]), 2),
        "worst_rms_time_s": round(worst_idx * hop / rate, 4),
    }


def _measure_lr_lag(left: np.ndarray, right: np.ndarray, rate: int, freq_hz: float) -> int:
    max_lag = max(8, min(64, int(round(rate / (2.5 * max(freq_hz, 20.0))))))
    if len(left) <= 2 * max_lag + 16:
        return 0
    ref = left[max_lag:-max_lag]
    best_lag, best_corr = 0, -float("inf")
    for lag in range(-max_lag, max_lag + 1):
        shifted = right[max_lag + lag : len(right) - max_lag + lag]
        corr = float(np.dot(ref, shifted))
        if corr > best_corr:
            best_corr = corr
            best_lag = lag
    return best_lag


def _evaluate_channel(
    ch_idx: int,
    x: np.ndarray,
    rate: int,
    expected_hz: float,
    cfg: dict,
    failures: list[str],
) -> tuple[dict, dict]:
    spec = _analyze_spectrum(x, rate)
    pitch_err = abs(spec["measured_freq_hz"] - expected_hz)
    clicks, max_d2 = _detect_d2_clicks(x, rate, spec["measured_freq_hz"], cfg["click_threshold"])
    rms_info = _check_rms_dropouts(x, rate, cfg["rms_hop_ms"], cfg["rms_tolerance_db"])

    if rms_info["nominal_rms_db"] < -60.0:
        failures.append(f"ch{ch_idx} audio is silent (nominal RMS {rms_info['nominal_rms_db']:.1f} dBFS)")
    if spec["snr_db"] < cfg["min_snr_db"]:
        failures.append(f"ch{ch_idx} SNR {spec['snr_db']:.2f} dB below min {cfg['min_snr_db']:.1f} dB")
    if spec["thdn_db"] > cfg["max_thdn_db"]:
        failures.append(
            f"ch{ch_idx} THD+N {spec['thdn_db']:.2f} dB exceeds max {cfg['max_thdn_db']:.1f} dB "
            "(harmonic distortion / clipping)"
        )
    if clicks > cfg["max_clicks"]:
        failures.append(
            f"ch{ch_idx} detected {clicks} click/discontinuity event(s) "
            f"(max normalized d2={max_d2:.2f}x > {cfg['click_threshold']:.1f}x)"
        )
    if rms_info["dropout_windows"] > 0:
        failures.append(
            f"ch{ch_idx} RMS dropout: {rms_info['dropout_windows']} window(s) outside "
            f"+/-{cfg['rms_tolerance_db']:.1f} dB (worst {rms_info['worst_rms_dev_db']:.2f} dB "
            f"at +{rms_info['worst_rms_time_s']:.3f}s)"
        )
    if pitch_err >= cfg["max_pitch_error_hz"]:
        failures.append(
            f"ch{ch_idx} pitch error {pitch_err:.3f} Hz exceeds max {cfg['max_pitch_error_hz']:.2f} Hz "
            f"(expected {expected_hz:.2f} Hz, measured {spec['measured_freq_hz']:.2f} Hz)"
        )
    report = {
        "channel": ch_idx,
        "expected_freq_hz": expected_hz,
        "measured_freq_hz": round(spec["measured_freq_hz"], 3),
        "pitch_error_hz": round(pitch_err, 4),
        "snr_db": round(spec["snr_db"], 2),
        "thdn_db": round(spec["thdn_db"], 2),
        "click_count": clicks,
        "max_norm_d2": round(max_d2, 2),
        **rms_info,
    }
    return report, spec


def _audio_config(args: argparse.Namespace) -> dict:
    lossy = args.profile in ("lossy", "aac")
    return {
        "min_snr_db": args.min_snr_db if args.min_snr_db is not None else (45.0 if lossy else 70.0),
        "max_thdn_db": args.max_thdn_db if args.max_thdn_db is not None else (-40.0 if lossy else -65.0),
        "click_threshold": args.click_threshold if args.click_threshold is not None else (12.0 if lossy else 4.0),
        "max_clicks": args.max_clicks,
        "rms_tolerance_db": args.rms_tolerance_db,
        "rms_hop_ms": args.rms_hop_ms,
        "min_separation_db": args.min_separation_db,
        "max_lr_lag_samples": args.max_lr_lag_samples,
        "max_pitch_error_hz": args.max_pitch_error_hz,
    }


def _check_stereo_metrics(
    mode: str,
    trimmed: np.ndarray,
    specs: list[dict],
    rate: int,
    freq_l: float,
    freq_r: float,
    cfg: dict,
    failures: list[str],
) -> tuple[float | None, int | None]:
    if trimmed.shape[1] < 2:
        if mode in ("dual-tone", "shared-tone"):
            failures.append(f"expected stereo (>=2 channels) for {mode}, got {trimmed.shape[1]}")
        return None, None
    if mode == "dual-tone":
        p0, df0 = specs[0]["pwr"], specs[0]["df"]
        p1, df1 = specs[1]["pwr"], specs[1]["df"]
        sep_l = 10.0 * math.log10(max(_band_power(p0, df0, freq_l), 1e-20) / max(_band_power(p0, df0, freq_r), 1e-20))
        sep_r = 10.0 * math.log10(max(_band_power(p1, df1, freq_r), 1e-20) / max(_band_power(p1, df1, freq_l), 1e-20))
        sep_db = round(min(sep_l, sep_r), 2)
        if sep_db < cfg["min_separation_db"]:
            failures.append(
                f"stereo separation {sep_db:.2f} dB below min {cfg['min_separation_db']:.1f} dB "
                f"(L={sep_l:.1f} dB, R={sep_r:.1f} dB; mono collapse / crosstalk)"
            )
        return sep_db, None
    if mode == "shared-tone":
        lag = _measure_lr_lag(trimmed[:, 0], trimmed[:, 1], rate, freq_l)
        if abs(lag) > cfg["max_lr_lag_samples"]:
            failures.append(
                f"L/R cross-correlation lag {lag} sample(s) exceeds max {cfg['max_lr_lag_samples']} (phase skew)"
            )
        return None, lag
    return None, None


def verify_audio(args: argparse.Namespace) -> dict:
    samples, rate = load_audio(
        args.path,
        raw_pcm=args.raw_pcm,
        sample_rate=args.sample_rate,
        channels=args.channels,
        sample_fmt=args.sample_fmt,
    )
    cfg = _audio_config(args)
    guard_n = int(round(args.guard_s * rate))
    duration_s = len(samples) / rate
    if len(samples) <= 2 * guard_n + max(128, int(0.05 * rate)):
        return {
            "kind": "audio",
            "passed": False,
            "failures": [f"audio duration {duration_s:.3f}s too short for guard {args.guard_s:.2f}s"],
            "sample_rate": rate,
            "channels": int(samples.shape[1]),
            "duration_s": round(duration_s, 4),
        }
    trimmed = samples[guard_n : len(samples) - guard_n]
    freq_l = args.freq_l
    freq_r = args.freq_l if args.mode == "shared-tone" else args.freq_r
    expected_freqs = [freq_l] if args.mode == "mono" else [freq_l, freq_r]

    failures: list[str] = []
    per_channel: list[dict] = []
    specs: list[dict] = []
    for ch in range(min(trimmed.shape[1], len(expected_freqs))):
        rep, spec = _evaluate_channel(ch, trimmed[:, ch], rate, expected_freqs[ch], cfg, failures)
        per_channel.append(rep)
        specs.append(spec)

    sep_db, lr_lag = _check_stereo_metrics(args.mode, trimmed, specs, rate, freq_l, freq_r, cfg, failures)
    return {
        "kind": "audio",
        "passed": len(failures) == 0,
        "failures": failures,
        "sample_rate": rate,
        "channels": int(samples.shape[1]),
        "duration_s": round(duration_s, 4),
        "profile": args.profile,
        "mode": args.mode,
        "per_channel": per_channel,
        "stereo_separation_db": sep_db,
        "lr_lag_samples": lr_lag,
    }


# ---------------------------------------------------------------------------
# Video calibration pattern, barcode, ROI, PTS, PSNR/SSIM
# ---------------------------------------------------------------------------


def _build_color_bars_yuv(width: int, height: int, space: str, color_range: str) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    y_plane = np.empty((height, width), dtype=np.uint8)
    u_plane = np.full((height // 2, width // 2), 128, dtype=np.uint8)
    v_plane = np.full((height // 2, width // 2), 128, dtype=np.uint8)
    n_bars = len(COLOR_BARS_RGB)
    for i, (_, (r, g, b)) in enumerate(COLOR_BARS_RGB):
        x0 = (i * width) // n_bars
        x1 = ((i + 1) * width) // n_bars
        yv, uv, vv = rgb_to_yuv_scalar(r, g, b, space, color_range)
        y_plane[BARCODE_HEIGHT:, x0:x1] = yv
        u_plane[BARCODE_HEIGHT // 2 :, x0 // 2 : x1 // 2] = uv
        v_plane[BARCODE_HEIGHT // 2 :, x0 // 2 : x1 // 2] = vv
    return y_plane, u_plane, v_plane


def _stamp_barcode_y(y_plane: np.ndarray, frame_index: int, color_range: str) -> None:
    width = y_plane.shape[1]
    hi = 235 if _norm_range(color_range) == "limited" else 255
    lo = 16 if _norm_range(color_range) == "limited" else 0
    word = ((frame_index & 0xFFFF) << 4) | crc4_frame_index(frame_index & 0xFFFF)
    for bit_pos in range(BARCODE_BITS):
        bit = (word >> (BARCODE_BITS - 1 - bit_pos)) & 1
        x0 = (bit_pos * width) // BARCODE_BITS
        x1 = ((bit_pos + 1) * width) // BARCODE_BITS
        y_plane[:BARCODE_HEIGHT, x0:x1] = hi if bit else lo


def render_calibration_rgb(width: int, height: int, frame_index: int) -> np.ndarray:
    """Render an HxWx3 uint8 RGB calibration frame (top 16px barcode + 8 color bars)."""
    rgb = np.zeros((height, width, 3), dtype=np.uint8)
    n_bars = len(COLOR_BARS_RGB)
    for i, (_, color) in enumerate(COLOR_BARS_RGB):
        x0 = (i * width) // n_bars
        x1 = ((i + 1) * width) // n_bars
        rgb[BARCODE_HEIGHT:, x0:x1] = color
    word = ((frame_index & 0xFFFF) << 4) | crc4_frame_index(frame_index & 0xFFFF)
    for bit_pos in range(BARCODE_BITS):
        bit = (word >> (BARCODE_BITS - 1 - bit_pos)) & 1
        x0 = (bit_pos * width) // BARCODE_BITS
        x1 = ((bit_pos + 1) * width) // BARCODE_BITS
        rgb[:BARCODE_HEIGHT, x0:x1] = 255 if bit else 0
    return rgb


def decode_barcode(y_plane: np.ndarray) -> tuple[int | None, bool]:
    """Decode (frame_index, crc_ok) from top 16 px luma strip."""
    width = y_plane.shape[1]
    strip = y_plane[4 : BARCODE_HEIGHT - 4]
    means = np.empty(BARCODE_BITS, dtype=np.float64)
    for b in range(BARCODE_BITS):
        x0 = (b * width) // BARCODE_BITS
        x1 = ((b + 1) * width) // BARCODE_BITS
        pad = max(1, (x1 - x0) // 4)
        means[b] = float(np.mean(strip[:, x0 + pad : max(x0 + pad + 1, x1 - pad)]))
    if float(means.max() - means.min()) < 60.0:
        return None, False
    thresh = 0.5 * float(means.min() + means.max())
    word = 0
    for val in means:
        word = (word << 1) | (1 if val >= thresh else 0)
    idx = (word >> 4) & 0xFFFF
    crc = word & 0xF
    return idx, (crc == crc4_frame_index(idx))


def _extract_yuv_planes(frame: av.VideoFrame, expect_space: str, expect_range: str) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    fmt = frame.format.name
    h, w = frame.height, frame.width
    if fmt in ("yuv420p", "yuvj420p"):
        y = np.frombuffer(frame.planes[0], dtype=np.uint8).reshape(h, frame.planes[0].line_size)[:, :w].copy()
        u = np.frombuffer(frame.planes[1], dtype=np.uint8).reshape(h // 2, frame.planes[1].line_size)[:, : w // 2].copy()
        v = np.frombuffer(frame.planes[2], dtype=np.uint8).reshape(h // 2, frame.planes[2].line_size)[:, : w // 2].copy()
        return y, u, v
    if fmt == "nv12":
        y = np.frombuffer(frame.planes[0], dtype=np.uint8).reshape(h, frame.planes[0].line_size)[:, :w].copy()
        uv = np.frombuffer(frame.planes[1], dtype=np.uint8).reshape(h // 2, frame.planes[1].line_size)[:, :w]
        return y, uv[:, 0::2].copy(), uv[:, 1::2].copy()
    if fmt in ("yuv444p", "yuvj444p"):
        y = np.frombuffer(frame.planes[0], dtype=np.uint8).reshape(h, frame.planes[0].line_size)[:, :w].copy()
        u_full = np.frombuffer(frame.planes[1], dtype=np.uint8).reshape(h, frame.planes[1].line_size)[:, :w]
        v_full = np.frombuffer(frame.planes[2], dtype=np.uint8).reshape(h, frame.planes[2].line_size)[:, :w]
        return y, u_full[0::2, 0::2].copy(), v_full[0::2, 0::2].copy()
    rgb = frame.to_ndarray(format="rgb24")
    return rgb_array_to_yuv420(rgb, expect_space, expect_range)


def _measure_color_bars(
    y: np.ndarray,
    u: np.ndarray,
    v: np.ndarray,
    space: str,
    color_range: str,
) -> tuple[float, float, float, list[dict]]:
    h, w = y.shape
    n_bars = len(COLOR_BARS_RGB)
    y0 = BARCODE_HEIGHT + (h - BARCODE_HEIGHT) // 4
    y1 = BARCODE_HEIGHT + (3 * (h - BARCODE_HEIGHT)) // 4
    max_yuv_err = 0.0
    max_uv_err = 0.0
    max_rgb_err = 0.0
    bars_out: list[dict] = []
    for i, (name, exp_rgb) in enumerate(COLOR_BARS_RGB):
        bx0 = (i * w) // n_bars
        bx1 = ((i + 1) * w) // n_bars
        pad = max(2, (bx1 - bx0) // 4)
        rx0, rx1 = bx0 + pad, bx1 - pad
        my = float(np.mean(y[y0:y1, rx0:rx1]))
        mu = float(np.mean(u[y0 // 2 : y1 // 2, rx0 // 2 : rx1 // 2]))
        mv = float(np.mean(v[y0 // 2 : y1 // 2, rx0 // 2 : rx1 // 2]))
        exp_yuv = rgb_to_yuv_scalar(*exp_rgb, space, color_range)
        uv_err = max(abs(mu - exp_yuv[1]), abs(mv - exp_yuv[2]))
        yuv_err = max(abs(my - exp_yuv[0]), uv_err)
        meas_rgb = yuv_to_rgb_scalar(my, mu, mv, space, color_range)
        rgb_err = max(abs(meas_rgb[c] - exp_rgb[c]) for c in range(3))
        max_yuv_err = max(max_yuv_err, yuv_err)
        max_uv_err = max(max_uv_err, uv_err)
        max_rgb_err = max(max_rgb_err, rgb_err)
        bars_out.append({
            "name": name,
            "yuv_err_lsb": round(yuv_err, 2),
            "uv_err_lsb": round(uv_err, 2),
            "rgb_err_lsb": round(rgb_err, 2),
        })
    return round(max_yuv_err, 2), round(max_uv_err, 2), round(max_rgb_err, 2), bars_out


def _update_bar_report(
    bar_report: dict,
    frame_pos: int,
    y: np.ndarray,
    u: np.ndarray,
    v: np.ndarray,
    space: str,
    color_range: str,
) -> None:
    max_yuv, max_uv, max_rgb, bars = _measure_color_bars(y, u, v, space, color_range)
    bar_report["checked_frames"] += 1
    if (
        bar_report["checked_frames"] == 1
        or max_yuv > bar_report["max_yuv_lsb_error"]
        or max_uv > bar_report["max_uv_lsb_error"]
    ):
        bar_report["max_yuv_lsb_error"] = max(bar_report["max_yuv_lsb_error"], max_yuv)
        bar_report["max_uv_lsb_error"] = max(bar_report["max_uv_lsb_error"], max_uv)
        bar_report["max_rgb_lsb_error"] = max(bar_report["max_rgb_lsb_error"], max_rgb)
        bar_report["worst_frame_index"] = frame_pos
        bar_report["bars"] = bars
    elif max_rgb > bar_report["max_rgb_lsb_error"]:
        bar_report["max_rgb_lsb_error"] = max_rgb


def _box_mean(img: np.ndarray, k: int = 8) -> np.ndarray:
    pad = np.pad(img, ((1, 0), (1, 0)), mode="constant")
    cs = pad.cumsum(axis=0).cumsum(axis=1)
    return (cs[k:, k:] - cs[:-k, k:] - cs[k:, :-k] + cs[:-k, :-k]) / (k * k)


def _compute_psnr_ssim(ref_y: np.ndarray, meas_y: np.ndarray) -> tuple[float, float]:
    x = ref_y.astype(np.float64)
    y = meas_y.astype(np.float64)
    mse = float(np.mean((x - y) ** 2))
    psnr = 100.0 if mse < 1e-10 else 10.0 * math.log10((255.0 * 255.0) / mse)
    k = min(8, x.shape[0], x.shape[1])
    mu_x = _box_mean(x, k)
    mu_y = _box_mean(y, k)
    sig_x2 = np.maximum(_box_mean(x * x, k) - mu_x * mu_x, 0.0)
    sig_y2 = np.maximum(_box_mean(y * y, k) - mu_y * mu_y, 0.0)
    sig_xy = _box_mean(x * y, k) - mu_x * mu_y
    c1, c2 = (0.01 * 255.0) ** 2, (0.03 * 255.0) ** 2
    num = (2.0 * mu_x * mu_y + c1) * (2.0 * sig_xy + c2)
    den = (mu_x * mu_x + mu_y * mu_y + c1) * (sig_x2 + sig_y2 + c2)
    return psnr, float(np.mean(num / den))


def _check_vui(cc: av.CodecContext, args: argparse.Namespace, failures: list[str]) -> dict:
    vui = {
        "color_space": COLOR_SPACE_MAP.get(cc.colorspace, str(cc.colorspace)),
        "color_range": COLOR_RANGE_MAP.get(cc.color_range, str(cc.color_range)),
        "color_primaries": COLOR_PRIMARIES_MAP.get(cc.color_primaries, str(cc.color_primaries)),
        "color_trc": COLOR_TRC_MAP.get(cc.color_trc, str(cc.color_trc)),
    }
    if args.no_check_vui:
        return vui
    checks = (
        ("color_space", vui["color_space"], _norm_space(args.expect_color_space)),
        ("color_range", vui["color_range"], _norm_range(args.expect_color_range)),
        ("color_primaries", vui["color_primaries"], _norm_space(args.expect_color_primaries)),
        ("color_trc", vui["color_trc"], _norm_space(args.expect_color_trc)),
    )
    for field, actual, expected in checks:
        if actual != expected:
            failures.append(f"VUI {field} mismatch: got '{actual}', expected '{expected}'")
    return vui


def _check_barcode_sequence(indices: list[int], crc_errors: int, max_drop_dup_ratio: float, failures: list[str]) -> dict:
    out_of_order = 0
    drops = 0
    duplicates = 0
    first_inversion: tuple[int, int] | None = None
    for k in range(1, len(indices)):
        prev, curr = indices[k - 1], indices[k]
        if curr < prev:
            out_of_order += 1
            if first_inversion is None:
                first_inversion = (prev, curr)
        elif curr == prev:
            duplicates += 1
        elif curr > prev + 1:
            drops += curr - prev - 1
    span = (max(indices) - min(indices) + 1) if indices else 0
    ratio = (drops + duplicates) / max(span, 1)
    if crc_errors > 0:
        failures.append(f"frame barcode CRC/contrast errors on {crc_errors} frame(s)")
    if out_of_order > 0:
        failures.append(
            f"video frame barcode out-of-order: {out_of_order} inversion(s) "
            f"(frame {first_inversion[1]} after {first_inversion[0]})"
        )
    if ratio >= max_drop_dup_ratio:
        failures.append(
            f"video frame drops/duplicates: {drops} drop(s), {duplicates} duplicate(s) "
            f"({ratio * 100.0:.2f}% >= {max_drop_dup_ratio * 100.0:.2f}%)"
        )
    return {
        "decoded_count": len(indices),
        "crc_errors": crc_errors,
        "out_of_order": out_of_order,
        "drops": drops,
        "duplicates": duplicates,
        "drop_dup_ratio": round(ratio, 4),
    }


def _check_pts_pacing(
    pts_list: list[float],
    fps: float,
    max_drift_ratio: float,
    max_jitter_ratio: float,
    failures: list[str],
) -> dict:
    nominal_dt = 1.0 / fps
    if len(pts_list) < 2:
        return {
            "monotonic": True,
            "non_monotonic_count": 0,
            "median_dt_s": nominal_dt,
            "nominal_dt_s": round(nominal_dt, 6),
            "p99_jitter_s": 0.0,
        }
    deltas = np.diff(np.array(pts_list, dtype=np.float64))
    non_mono = int(np.sum(deltas <= 0.0))
    median_dt = float(np.median(deltas))
    p99_jitter = float(np.percentile(np.abs(deltas - nominal_dt), 99))
    if non_mono > 0:
        failures.append(f"decoded PTS non-monotonic: {non_mono} non-increasing timestamp step(s)")
    if abs(median_dt - nominal_dt) / nominal_dt > max_drift_ratio:
        failures.append(
            f"median PTS interval {median_dt * 1000.0:.3f} ms deviates >{max_drift_ratio * 100.0:.1f}% "
            f"from nominal {nominal_dt * 1000.0:.3f} ms"
        )
    if p99_jitter >= max_jitter_ratio * nominal_dt:
        failures.append(
            f"PTS p99 jitter {p99_jitter * 1000.0:.3f} ms >= {max_jitter_ratio:.2f}x "
            f"frame interval ({nominal_dt * 1000.0:.3f} ms)"
        )
    return {
        "monotonic": non_mono == 0,
        "non_monotonic_count": non_mono,
        "median_dt_s": round(median_dt, 6),
        "nominal_dt_s": round(nominal_dt, 6),
        "p99_jitter_s": round(p99_jitter, 6),
    }


def _evaluate_video_quality(
    psnrs: list[float],
    ssims: list[float],
    min_psnr_db: float,
    min_ssim: float,
    failures: list[str],
) -> dict:
    if not psnrs:
        failures.append("no barcode-aligned reference frames available for PSNR/SSIM")
        return {"min_psnr_db": 0.0, "mean_psnr_db": 0.0, "min_ssim": 0.0, "mean_ssim": 0.0}
    min_p, mean_p = min(psnrs), float(np.mean(psnrs))
    min_s, mean_s = min(ssims), float(np.mean(ssims))
    if min_p < min_psnr_db:
        failures.append(f"video PSNR {min_p:.2f} dB below min {min_psnr_db:.1f} dB")
    if min_s < min_ssim:
        failures.append(f"video SSIM {min_s:.4f} below min {min_ssim:.2f}")
    return {
        "min_psnr_db": round(min_p, 2),
        "mean_psnr_db": round(mean_p, 2),
        "min_ssim": round(min_s, 4),
        "mean_ssim": round(mean_s, 4),
    }


def _decode_video_frames(
    path: Path,
    args: argparse.Namespace,
    failures: list[str],
) -> tuple[dict, int, int, float, list[int], int, list[float], list[float], list[float], dict]:
    space = _norm_space(args.expect_color_space)
    color_range = _norm_range(args.expect_color_range)
    indices: list[int] = []
    crc_errors = 0
    pts_list: list[float] = []
    psnrs: list[float] = []
    ssims: list[float] = []
    bar_report: dict = {
        "max_yuv_lsb_error": 0.0,
        "max_uv_lsb_error": 0.0,
        "max_rgb_lsb_error": 0.0,
        "checked_frames": 0,
        "worst_frame_index": 0,
        "bars": [],
    }
    ref_base_y: np.ndarray | None = None
    width = height = 0

    with av.open(str(path)) as container:
        vstream = container.streams.video[0]
        vui = _check_vui(vstream.codec_context, args, failures)
        fps = args.fps or (float(vstream.average_rate) if vstream.average_rate else 30.0)
        tb = float(vstream.time_base) if vstream.time_base else (1.0 / fps)
        for frame_pos, frame in enumerate(container.decode(vstream)):
            y, u, v = _extract_yuv_planes(frame, space, color_range)
            if ref_base_y is None:
                height, width = y.shape
                ref_base_y, _, _ = _build_color_bars_yuv(width, height, space, color_range)
            if args.expect_color_bars:
                _update_bar_report(bar_report, frame_pos, y, u, v, space, color_range)
            if frame.pts is not None:
                pts_list.append(float(frame.pts * tb))
            idx, crc_ok = decode_barcode(y)
            if idx is None or not crc_ok:
                crc_errors += 1
                continue
            indices.append(idx)
            ref_y = ref_base_y.copy()
            _stamp_barcode_y(ref_y, idx, color_range)
            psnr, ssim = _compute_psnr_ssim(ref_y, y)
            psnrs.append(psnr)
            ssims.append(ssim)
    return vui, width, height, fps, indices, crc_errors, pts_list, psnrs, ssims, bar_report


def verify_video(args: argparse.Namespace) -> dict:
    failures: list[str] = []
    min_psnr = args.min_psnr_db if args.min_psnr_db is not None else (38.0 if args.profile == "lossy" else 50.0)
    vui, width, height, fps, indices, crc_errors, pts_list, psnrs, ssims, bar_report = _decode_video_frames(
        args.path, args, failures
    )
    if args.expect_color_bars and bar_report["max_yuv_lsb_error"] > args.max_lsb_error:
        failures.append(
            f"color-bar YUV/chroma ROI error {bar_report['max_yuv_lsb_error']:.2f} LSB "
            f"(UV={bar_report['max_uv_lsb_error']:.2f} LSB) at frame {bar_report['worst_frame_index']} "
            f"exceeds max {args.max_lsb_error:.1f} LSB (possible color matrix, chroma, or range mismatch)"
        )
    if args.expect_color_bars and bar_report["max_rgb_lsb_error"] > args.max_lsb_error:
        failures.append(
            f"color-bar RGB ROI error {bar_report['max_rgb_lsb_error']:.2f} LSB "
            f"at frame {bar_report['worst_frame_index']} exceeds max {args.max_lsb_error:.1f} LSB"
        )
    barcode = _check_barcode_sequence(indices, crc_errors, args.max_drop_dup_ratio, failures)
    pts = _check_pts_pacing(pts_list, fps, args.max_pts_drift_ratio, args.max_jitter_ratio, failures)
    quality = _evaluate_video_quality(psnrs, ssims, min_psnr, args.min_ssim, failures)
    return {
        "kind": "video",
        "passed": len(failures) == 0,
        "failures": failures,
        "width": width,
        "height": height,
        "frames": len(indices) + crc_errors,
        "vui": vui,
        "color_bars": bar_report,
        "barcode": barcode,
        "pts": pts,
        "quality": quality,
    }


# ---------------------------------------------------------------------------
# A/V sync verification
# ---------------------------------------------------------------------------


def _detect_onsets(
    times: np.ndarray,
    level: np.ndarray,
    threshold: float,
    min_gap: float = 0.20,
    interpolate: bool = False,
) -> list[float]:
    out: list[float] = []
    above = level > threshold
    for i in range(1, len(level)):
        if above[i] and not above[i - 1]:
            t_hit = float(times[i])
            if interpolate and level[i] > level[i - 1]:
                frac = (threshold - float(level[i - 1])) / (float(level[i]) - float(level[i - 1]))
                t_hit = float(times[i - 1]) + frac * (float(times[i]) - float(times[i - 1]))
            if not out or t_hit - out[-1] > min_gap:
                out.append(t_hit)
    return out


def _audio_beep_envelope(
    mono: np.ndarray,
    start_s: float,
    rate: int,
    beep_hz: float,
) -> tuple[np.ndarray, np.ndarray]:
    win = max(4, rate // 1000)
    hop = max(1, win // 4)
    n_win = (len(mono) - win) // hop + 1
    if n_win <= 0:
        return np.empty(0, dtype=np.float64), np.empty(0, dtype=np.float64)
    t = np.arange(len(mono), dtype=np.float64) / rate
    demod = mono * np.exp(-2j * np.pi * beep_hz * (t + start_s))
    cs = np.concatenate([np.zeros(1, dtype=np.complex128), np.cumsum(demod)])
    starts = np.arange(n_win) * hop
    env = np.abs(cs[starts + win] - cs[starts]) / win
    # At 25% threshold crossing of a boxcar window of width win, onset is at start + 0.75 * win.
    times = start_s + (starts + 0.75 * win) / rate
    return times, env


def _flush_audio_segment(
    chunks: list[np.ndarray],
    seg_start: float,
    rate: int,
    beep_hz: float,
    out_t: list[np.ndarray],
    out_e: list[np.ndarray],
) -> None:
    if not chunks:
        return
    at, ae = _audio_beep_envelope(np.concatenate(chunks), seg_start, rate, beep_hz)
    if len(at):
        out_t.append(at)
        out_e.append(ae)


def _read_audio_beeps(path: Path, beep_hz: float) -> list[float]:
    seg_chunks: list[np.ndarray] = []
    seg_start = 0.0
    seg_samples = 0
    rate = 48000
    all_t: list[np.ndarray] = []
    all_e: list[np.ndarray] = []
    with av.open(str(path)) as container:
        astream = container.streams.audio[0]
        atb = float(astream.time_base)
        for frame in container.decode(astream):
            if frame.pts is None:
                continue
            pts_s = float(frame.pts * atb)
            mono = _frame_to_float64(frame).mean(axis=1)
            cur_rate = int(frame.sample_rate or 48000)
            if not seg_chunks:
                seg_start, rate = pts_s, cur_rate
            elif abs(pts_s - (seg_start + seg_samples / rate)) > 0.005 or cur_rate != rate:
                _flush_audio_segment(seg_chunks, seg_start, rate, beep_hz, all_t, all_e)
                seg_chunks, seg_start, seg_samples, rate = [], pts_s, 0, cur_rate
            seg_chunks.append(mono)
            seg_samples += len(mono)
    _flush_audio_segment(seg_chunks, seg_start, rate, beep_hz, all_t, all_e)
    if not all_t:
        return []
    at, ae = np.concatenate(all_t), np.concatenate(all_e)
    order = np.argsort(at)
    at, ae = at[order], ae[order]
    return _detect_onsets(at, ae, float(ae.max() * 0.25), interpolate=True) if ae.max() > 1e-4 else []


def _read_av_onsets(path: Path, beep_hz: float) -> tuple[list[float], list[float]]:
    ft_list: list[float] = []
    luma_list: list[float] = []
    with av.open(str(path)) as container:
        vstream = container.streams.video[0]
        vtb = float(vstream.time_base)
        for frame in container.decode(vstream):
            if frame.pts is None:
                continue
            ft_list.append(float(frame.pts * vtb))
            luma_list.append(float(frame.to_ndarray(format="gray").mean()))
    vt, vl = np.array(ft_list, dtype=np.float64), np.array(luma_list, dtype=np.float64)
    flashes = _detect_onsets(vt, vl, float((vl.min() + vl.max()) * 0.5)) if len(vl) and (vl.max() - vl.min()) >= 60.0 else []
    return flashes, _read_audio_beeps(path, beep_hz)


def _pair_flashes_and_beeps(flashes: list[float], beeps: list[float], max_window_s: float = 0.25) -> tuple[list[float], list[float]]:
    used: set[int] = set()
    paired_t: list[float] = []
    offsets_ms: list[float] = []
    for fv in flashes:
        best_i = -1
        best_dt = max_window_s
        for idx, bv in enumerate(beeps):
            if idx in used:
                continue
            dt = abs(bv - fv)
            if dt <= best_dt:
                best_dt = dt
                best_i = idx
        if best_i >= 0:
            used.add(best_i)
            paired_t.append(fv)
            offsets_ms.append((beeps[best_i] - fv) * 1000.0)
    return paired_t, offsets_ms


def verify_av_sync(args: argparse.Namespace) -> dict:
    flashes, beeps = _read_av_onsets(args.path, args.beep_hz)
    paired_t, offsets_ms = _pair_flashes_and_beeps(flashes, beeps)
    failures: list[str] = []
    if len(offsets_ms) < args.min_events:
        failures.append(
            f"A/V sync matched only {len(offsets_ms)} flash/beep pair(s) (need >= {args.min_events}; "
            f"flashes={len(flashes)}, beeps={len(beeps)})"
        )
        return {
            "kind": "av-sync",
            "passed": False,
            "failures": failures,
            "flashes": len(flashes),
            "beeps": len(beeps),
            "matched_pairs": len(offsets_ms),
            "av_offset_ms": None,
            "drift_ms_per_10s": None,
            "pair_offsets_ms": [],
        }
    av_offset_ms = float(np.median(offsets_ms))
    drift_ms_per_10s = 0.0
    if len(paired_t) >= 2 and (paired_t[-1] - paired_t[0]) > 0.5:
        slope_ms_per_s = float(np.polyfit(np.array(paired_t), np.array(offsets_ms), 1)[0])
        drift_ms_per_10s = slope_ms_per_s * 10.0
    if abs(av_offset_ms) > args.max_offset_ms:
        failures.append(f"A/V sync offset {av_offset_ms:.2f} ms exceeds max +/-{args.max_offset_ms:.1f} ms")
    if abs(drift_ms_per_10s) >= args.max_drift_ms_per_10s:
        failures.append(
            f"A/V sync drift slope {drift_ms_per_10s:.2f} ms/10s exceeds max +/-{args.max_drift_ms_per_10s:.1f} ms/10s"
        )
    return {
        "kind": "av-sync",
        "passed": len(failures) == 0,
        "failures": failures,
        "flashes": len(flashes),
        "beeps": len(beeps),
        "matched_pairs": len(offsets_ms),
        "av_offset_ms": round(av_offset_ms, 2),
        "drift_ms_per_10s": round(drift_ms_per_10s, 2),
        "pair_offsets_ms": [round(x, 2) for x in offsets_ms],
    }


# ---------------------------------------------------------------------------
# Container / packet-level verification (#8159)
# ---------------------------------------------------------------------------


def _is_flush_packet(pkt: av.Packet) -> bool:
    return pkt.dts is None and pkt.pts is None and pkt.size == 0


def _packet_to_record(pkt: av.Packet) -> dict:
    tb_obj = pkt.time_base or pkt.stream.time_base
    tb = float(tb_obj) if tb_obj else 0.0
    dts_s = float(pkt.dts * tb) if pkt.dts is not None and tb else None
    pts_s = float(pkt.pts * tb) if pkt.pts is not None and tb else None
    dur_s = float(pkt.duration * tb) if pkt.duration is not None and pkt.duration > 0 and tb else 0.0
    return {
        "stream": pkt.stream.type,
        "dts": pkt.dts,
        "pts": pkt.pts,
        "dts_s": dts_s,
        "pts_s": pts_s,
        "duration_s": dur_s,
        "size": int(pkt.size),
        "is_keyframe": bool(pkt.is_keyframe),
    }


def _collect_audio_frame_stats(frame: av.AudioFrame, stream_tb: float, state: dict) -> None:
    arr = frame.to_ndarray()
    if np.issubdtype(arr.dtype, np.floating):
        non_fin = int(np.sum(~np.isfinite(arr)))
        state["non_finite_samples"] += non_fin
    if frame.pts is not None:
        tb = float(frame.time_base) if frame.time_base else stream_tb
        pts_s = float(frame.pts * tb)
        rate = int(frame.sample_rate or state["default_rate"])
        if state["prev"] is not None:
            prev_pts_s, prev_samples, prev_rate = state["prev"]
            expected_ms = (prev_samples / max(prev_rate, 1)) * 1000.0
            actual_ms = (pts_s - prev_pts_s) * 1000.0
            gap_ms = abs(actual_ms - expected_ms)
            if gap_ms > state["max_gap_ms"]:
                state["max_gap_ms"] = gap_ms
            if gap_ms > state["max_allowed_gap_ms"]:
                state["gap_count"] += 1
                if state["first_gap"] is None:
                    state["first_gap"] = {
                        "frame": state["frames"],
                        "actual_ms": round(actual_ms, 3),
                        "expected_ms": round(expected_ms, 3),
                        "gap_ms": round(gap_ms, 3),
                    }
        state["prev"] = (pts_s, int(frame.samples), rate)
    state["frames"] += 1


def _decode_audio_packet_safe(pkt: av.Packet, stream_tb: float, state: dict) -> None:
    try:
        for frame in pkt.decode():
            _collect_audio_frame_stats(frame, stream_tb, state)
    except av.FFmpegError:
        state["decode_errors"] += 1


def _demux_container_records(
    path: Path,
    decode_audio: bool,
    max_audio_pts_gap_ms: float,
) -> tuple[list[dict], dict | None]:
    records: list[dict] = []
    audio_state: dict | None = None
    audio_tb = 0.0
    with av.open(str(path)) as container:
        if decode_audio and container.streams.audio:
            astream = container.streams.audio[0]
            audio_tb = float(astream.time_base) if astream.time_base else 0.0
            audio_state = {
                "frames": 0,
                "default_rate": int(astream.sample_rate or 48000),
                "prev": None,
                "max_gap_ms": 0.0,
                "gap_count": 0,
                "first_gap": None,
                "max_allowed_gap_ms": max_audio_pts_gap_ms,
                "non_finite_samples": 0,
                "decode_errors": 0,
            }
        for pkt in container.demux():
            if _is_flush_packet(pkt):
                if audio_state is not None and pkt.stream.type == "audio":
                    _decode_audio_packet_safe(pkt, audio_tb, audio_state)
                continue
            if pkt.stream.type not in ("video", "audio"):
                continue
            records.append(_packet_to_record(pkt))
            if audio_state is not None and pkt.stream.type == "audio":
                _decode_audio_packet_safe(pkt, audio_tb, audio_state)
    return records, audio_state


def _load_packet_json(path: Path) -> tuple[list[dict], dict | None]:
    data = json.loads(path.read_text(encoding="utf-8"))
    return list(data.get("packets", [])), data.get("audio_stats")


def _pkt_time_s(pkt: dict) -> float | None:
    return pkt["dts_s"] if pkt.get("dts_s") is not None else pkt.get("pts_s")


def _check_dts_monotonic(packets: list[dict], stream_type: str, strict: bool) -> tuple[str, dict, str | None]:
    name = "video_dts_monotonic" if stream_type == "video" else "audio_dts_monotonic"
    dts_vals = [(idx, p["dts"]) for idx, p in enumerate(packets) if p["stream"] == stream_type and p["dts"] is not None]
    violations = 0
    first_viol: dict | None = None
    for k in range(1, len(dts_vals)):
        _, prev_dts = dts_vals[k - 1]
        pkt_idx, curr_dts = dts_vals[k]
        bad = (curr_dts <= prev_dts) if strict else (curr_dts < prev_dts)
        if bad:
            violations += 1
            if first_viol is None:
                first_viol = {"packet_index": pkt_idx, "prev_dts": prev_dts, "curr_dts": curr_dts}
    details = {"passed": violations == 0, "checked_packets": len(dts_vals), "violations": violations, "first_violation": first_viol}
    msg = (
        f"[{name}] {stream_type} DTS non-monotonic: {violations} violation(s) (first: {first_viol})"
        if violations > 0
        else None
    )
    return name, details, msg


def _check_pts_ge_dts(packets: list[dict]) -> tuple[str, dict, str | None]:
    name = "pts_ge_dts"
    violations = 0
    checked = 0
    first_viol: dict | None = None
    for idx, p in enumerate(packets):
        if p.get("pts") is None or p.get("dts") is None:
            continue
        checked += 1
        if p["pts"] < p["dts"]:
            violations += 1
            if first_viol is None:
                first_viol = {"packet_index": idx, "stream": p["stream"], "pts": p["pts"], "dts": p["dts"]}
    details = {"passed": violations == 0, "checked_packets": checked, "violations": violations, "first_violation": first_viol}
    msg = f"[{name}] {violations} packet(s) with PTS < DTS (first: {first_viol})" if violations > 0 else None
    return name, details, msg


def _check_zero_byte_packets(packets: list[dict]) -> tuple[str, dict, str | None]:
    name = "no_zero_byte_packets"
    zeros = [idx for idx, p in enumerate(packets) if int(p["size"]) <= 0]
    details = {"passed": len(zeros) == 0, "zero_byte_count": len(zeros), "first_index": zeros[0] if zeros else None}
    msg = f"[{name}] found {len(zeros)} zero-byte packet(s) (first index: {zeros[0]})" if zeros else None
    return name, details, msg


def _check_initial_keyframe(video_packets: list[dict], require_initial: bool) -> tuple[str, dict, str | None]:
    name = "initial_keyframe"
    if not video_packets or not require_initial:
        return name, {"passed": True, "skipped": not video_packets or not require_initial}, None
    first_kf = bool(video_packets[0]["is_keyframe"])
    details = {"passed": first_kf, "first_video_is_keyframe": first_kf}
    msg = f"[{name}] first video packet is not a keyframe" if not first_kf else None
    return name, details, msg


def _check_gop_cadence(
    video_packets: list[dict],
    max_gop_frames: int | None,
    max_gop_s: float | None,
) -> tuple[str, dict, str | None]:
    name = "gop_cadence"
    if not video_packets:
        return name, {"passed": True, "skipped": True}, None
    kf_idx = [i for i, p in enumerate(video_packets) if p["is_keyframe"]]
    times = [_pkt_time_s(p) for p in video_packets]
    valid_t = [t for t in times if t is not None]
    last_end_s = (valid_t[-1] + max(0.0, float(video_packets[-1].get("duration_s") or 0.0))) if valid_t else 0.0
    if not kf_idx:
        worst_frames = len(video_packets)
        worst_s = (last_end_s - valid_t[0]) if valid_t else 0.0
    else:
        frame_spans = [kf_idx[j] - kf_idx[j - 1] for j in range(1, len(kf_idx))]
        frame_spans.append(len(video_packets) - kf_idx[-1])
        worst_frames = max(frame_spans)
        kf_times = [times[i] for i in kf_idx if times[i] is not None]
        time_spans = [kf_times[j] - kf_times[j - 1] for j in range(1, len(kf_times))]
        if kf_times:
            time_spans.append(max(0.0, last_end_s - kf_times[-1]))
        worst_s = max(time_spans) if time_spans else 0.0
    bad_frames = max_gop_frames is not None and worst_frames > max_gop_frames
    bad_s = max_gop_s is not None and worst_s > max_gop_s + 1e-3
    passed = not (bad_frames or bad_s)
    details = {
        "passed": passed,
        "keyframe_count": len(kf_idx),
        "max_gop_frames": worst_frames,
        "max_gop_s": round(worst_s, 4),
    }
    msg = (
        f"[{name}] GOP exceeded bounds: max_gop_frames={worst_frames} (limit {max_gop_frames}), "
        f"max_gop_s={worst_s:.3f}s (limit {max_gop_s}s)"
        if not passed
        else None
    )
    return name, details, msg


def _stream_duration_s(packets: list[dict]) -> float:
    starts: list[float] = []
    ends: list[float] = []
    for p in packets:
        t = _pkt_time_s(p)
        if t is None:
            continue
        starts.append(t)
        ends.append(t + max(0.0, float(p.get("duration_s") or 0.0)))
    if not starts:
        return 0.0
    dur = max(ends) - min(starts)
    return dur if dur > 0.0 else (max(starts) - min(starts))


def _sliding_peak_kbps(packets: list[dict]) -> float:
    timed = sorted(
        ((_pkt_time_s(p), int(p["size"])) for p in packets if _pkt_time_s(p) is not None),
        key=lambda item: item[0],
    )
    if not timed:
        return 0.0
    lo = 0
    win_bytes = 0
    max_bytes = 0
    for hi, (t_hi, sz_hi) in enumerate(timed):
        win_bytes += sz_hi
        while lo < hi and (t_hi - timed[lo][0]) >= 1.0:
            win_bytes -= timed[lo][1]
            lo += 1
        if win_bytes > max_bytes:
            max_bytes = win_bytes
    return (max_bytes * 8.0) / 1000.0


def _check_bitrate_metrics(
    packets: list[dict],
    video_packets: list[dict],
    args: argparse.Namespace,
) -> list[tuple[str, dict, str | None]]:
    total_dur = _stream_duration_s(packets)
    video_dur = _stream_duration_s(video_packets)
    total_kbps = (sum(int(p["size"]) for p in packets) * 8.0 / (total_dur * 1000.0)) if total_dur > 0.0 else 0.0
    video_kbps = (sum(int(p["size"]) for p in video_packets) * 8.0 / (video_dur * 1000.0)) if video_dur > 0.0 else 0.0
    scoped_pkts = video_packets if (args.bitrate_scope == "video" and video_packets) else packets
    scoped_kbps = video_kbps if (args.bitrate_scope == "video" and video_packets) else total_kbps

    below = args.min_bitrate_kbps is not None and scoped_kbps < args.min_bitrate_kbps
    above = args.max_bitrate_kbps is not None and scoped_kbps > args.max_bitrate_kbps
    env_passed = not (below or above)
    env_details = {
        "passed": env_passed,
        "scope": "video" if (args.bitrate_scope == "video" and video_packets) else "total",
        "mean_bitrate_kbps": round(scoped_kbps, 2),
        "video_bitrate_kbps": round(video_kbps, 2),
        "total_bitrate_kbps": round(total_kbps, 2),
    }
    env_msg = (
        f"[bitrate_envelope] {env_details['scope']} bitrate {scoped_kbps:.2f} kbps outside "
        f"[{args.min_bitrate_kbps}, {args.max_bitrate_kbps}] kbps"
        if not env_passed
        else None
    )

    peak_kbps = _sliding_peak_kbps(scoped_pkts)
    peak_ratio = (peak_kbps / scoped_kbps) if scoped_kbps > 0.0 else 0.0
    ratio_bad = args.max_peak_bitrate_ratio is not None and peak_ratio > args.max_peak_bitrate_ratio
    ratio_details = {
        "passed": not ratio_bad,
        "peak_1s_bitrate_kbps": round(peak_kbps, 2),
        "mean_bitrate_kbps": round(scoped_kbps, 2),
        "peak_bitrate_ratio": round(peak_ratio, 3),
    }
    ratio_msg = (
        f"[peak_bitrate_ratio] 1s sliding peak/mean ratio {peak_ratio:.3f}x "
        f"({peak_kbps:.1f}/{scoped_kbps:.1f} kbps) exceeds max {args.max_peak_bitrate_ratio:.2f}x"
        if ratio_bad
        else None
    )
    return [("bitrate_envelope", env_details, env_msg), ("peak_bitrate_ratio", ratio_details, ratio_msg)]


def _check_av_interleave(packets: list[dict], max_skew_s: float) -> tuple[str, dict, str | None]:
    name = "av_interleave_skew"
    last_v: float | None = None
    last_a: float | None = None
    max_skew = 0.0
    for p in packets:
        t = _pkt_time_s(p)
        if t is None:
            continue
        if p["stream"] == "video":
            last_v = t
        elif p["stream"] == "audio":
            last_a = t
        if last_v is not None and last_a is not None:
            skew = abs(last_v - last_a)
            if skew > max_skew:
                max_skew = skew
    passed = max_skew <= max_skew_s
    details = {"passed": passed, "max_interleave_skew_s": round(max_skew, 4)}
    msg = f"[{name}] file-order A/V interleave skew {max_skew:.4f}s exceeds max {max_skew_s:.3f}s" if not passed else None
    return name, details, msg


def _check_av_duration_alignment(
    video_packets: list[dict],
    audio_packets: list[dict],
    max_delta_s: float,
) -> tuple[str, dict, str | None]:
    name = "av_duration_alignment"
    v_dur = _stream_duration_s(video_packets)
    a_dur = _stream_duration_s(audio_packets)
    delta = abs(v_dur - a_dur)
    passed = delta <= max_delta_s
    details = {
        "passed": passed,
        "video_duration_s": round(v_dur, 4),
        "audio_duration_s": round(a_dur, 4),
        "duration_delta_s": round(delta, 4),
    }
    msg = (
        f"[{name}] A/V duration delta {delta:.4f}s (video={v_dur:.3f}s, audio={a_dur:.3f}s) "
        f"exceeds max {max_delta_s:.3f}s"
        if not passed
        else None
    )
    return name, details, msg


def _check_audio_frames(audio_stats: dict, max_gap_ms: float) -> list[tuple[str, dict, str | None]]:
    gap_ok = float(audio_stats["max_gap_ms"]) <= max_gap_ms
    gap_details = {
        "passed": gap_ok,
        "decoded_frames": int(audio_stats["frames"]),
        "max_audio_pts_gap_ms": round(float(audio_stats["max_gap_ms"]), 3),
        "gap_count": int(audio_stats["gap_count"]),
        "first_gap": audio_stats.get("first_gap"),
    }
    gap_msg = (
        f"[audio_pts_continuity] audio frame PTS gap {audio_stats['max_gap_ms']:.3f} ms "
        f"exceeds max {max_gap_ms:.2f} ms (count={audio_stats['gap_count']}, first={audio_stats.get('first_gap')})"
        if not gap_ok
        else None
    )
    non_fin = int(audio_stats["non_finite_samples"])
    fin_details = {"passed": non_fin == 0, "non_finite_samples": non_fin}
    fin_msg = f"[audio_finite_samples] detected {non_fin} NaN/Inf decoded audio sample(s)" if non_fin > 0 else None
    return [("audio_pts_continuity", gap_details, gap_msg), ("audio_finite_samples", fin_details, fin_msg)]


def verify_container(args: argparse.Namespace) -> dict:
    if args.packet_json:
        packets, audio_stats = _load_packet_json(args.path)
    else:
        packets, audio_stats = _demux_container_records(
            args.path,
            decode_audio=not args.no_decode_audio,
            max_audio_pts_gap_ms=args.max_audio_pts_gap_ms,
        )
    video_packets = [p for p in packets if p["stream"] == "video"]
    audio_packets = [p for p in packets if p["stream"] == "audio"]

    check_results: list[tuple[str, dict, str | None]] = [
        _check_dts_monotonic(packets, "video", strict=True),
        _check_dts_monotonic(packets, "audio", strict=False),
        _check_pts_ge_dts(packets),
        _check_zero_byte_packets(packets),
        _check_initial_keyframe(video_packets, args.require_initial_keyframe),
        _check_gop_cadence(video_packets, args.max_gop_frames, args.max_gop_s),
        *_check_bitrate_metrics(packets, video_packets, args),
    ]
    if video_packets and audio_packets:
        check_results.append(_check_av_interleave(packets, args.max_interleave_skew_s))
        check_results.append(_check_av_duration_alignment(video_packets, audio_packets, args.max_duration_delta_s))
    if audio_stats is not None:
        check_results.extend(_check_audio_frames(audio_stats, args.max_audio_pts_gap_ms))

    checks: dict[str, dict] = {}
    failed_checks: list[str] = []
    failures: list[str] = []
    for name, details, msg in check_results:
        checks[name] = details
        if not details["passed"]:
            failed_checks.append(name)
            if msg:
                failures.append(msg)
    return {
        "kind": "container",
        "passed": len(failed_checks) == 0,
        "failed_checks": failed_checks,
        "failures": failures,
        "packet_counts": {"total": len(packets), "video": len(video_packets), "audio": len(audio_packets)},
        "checks": checks,
    }


# ---------------------------------------------------------------------------
# Reference fixture generators
# ---------------------------------------------------------------------------


def _write_png_rgb24(path: Path, rgb: np.ndarray) -> None:
    h, w, _ = rgb.shape

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw_rows = b"".join(b"\x00" + rgb[row].tobytes() for row in range(h))
    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw_rows, level=1)) + chunk(b"IEND", b"")
    path.write_bytes(png)


def _encode_aac_audio(path: Path, stereo: np.ndarray, sample_rate: int) -> None:
    with av.open(str(path), "w") as container:
        stream = container.add_stream("aac", rate=sample_rate)
        stream.layout = "stereo"
        stream.bit_rate = 256000
        frame_size = 1024
        planar = np.ascontiguousarray(stereo.T.astype(np.float32))
        for start in range(0, planar.shape[1], frame_size):
            chunk = planar[:, start : start + frame_size]
            if chunk.shape[1] == 0:
                continue
            af = av.AudioFrame.from_ndarray(chunk, format="fltp", layout="stereo")
            af.sample_rate = sample_rate
            af.pts = start
            for pkt in stream.encode(af):
                container.mux(pkt)
        for pkt in stream.encode():
            container.mux(pkt)


def generate_audio(args: argparse.Namespace) -> dict:
    n = int(round(args.duration * args.sample_rate))
    t = np.arange(n, dtype=np.float64) / args.sample_rate
    freq_r = args.freq_l if args.mode == "shared-tone" else args.freq_r
    left = args.amplitude * np.sin(2.0 * np.pi * args.freq_l * t)
    right = args.amplitude * np.sin(2.0 * np.pi * freq_r * t)
    stereo = np.stack([left, right], axis=1)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    if args.format == "wav":
        pcm = np.clip(np.rint(stereo * 32767.0), -32768, 32767).astype("<i2")
        with wave.open(str(args.out), "wb") as wav:
            wav.setnchannels(2)
            wav.setsampwidth(2)
            wav.setframerate(args.sample_rate)
            wav.writeframes(pcm.tobytes())
    elif args.format == "raw-s16le":
        pcm = np.clip(np.rint(stereo * 32767.0), -32768, 32767).astype("<i2")
        args.out.write_bytes(pcm.tobytes())
    elif args.format == "raw-f32le":
        args.out.write_bytes(stereo.astype("<f4").tobytes())
    elif args.format == "aac":
        _encode_aac_audio(args.out, stereo, args.sample_rate)
    return {
        "kind": "generate-audio",
        "out": str(args.out),
        "format": args.format,
        "sample_rate": args.sample_rate,
        "duration_s": args.duration,
        "mode": args.mode,
    }


def _build_frame_order(count: int, start: int, drop_frame: int | None, swap_spec: str | None) -> list[int]:
    order = [start + i for i in range(count)]
    if drop_frame is not None:
        order = [idx for idx in order if idx != drop_frame]
    if swap_spec:
        a_str, b_str = swap_spec.split(",", 1)
        a, b = int(a_str), int(b_str)
        if a in order and b in order:
            ia, ib = order.index(a), order.index(b)
            order[ia], order[ib] = order[ib], order[ia]
    return order


def _pack_yuv420_frame(y: np.ndarray, u: np.ndarray, v: np.ndarray, pts: int) -> av.VideoFrame:
    h, w = y.shape
    packed = np.empty((h + h // 2, w), dtype=np.uint8)
    packed[:h, :] = y
    uv_flat = np.concatenate([u.ravel(), v.ravel()])
    packed[h:, :] = uv_flat.reshape(h // 2, w)
    frame = av.VideoFrame.from_ndarray(packed, format="yuv420p")
    frame.pts = pts
    return frame


def generate_video(args: argparse.Namespace) -> dict:
    args.out.parent.mkdir(parents=True, exist_ok=True)
    if args.codec == "png":
        rgb = render_calibration_rgb(args.width, args.height, args.frame_index)
        _write_png_rgb24(args.out, rgb)
        return {"kind": "generate-video", "out": str(args.out), "codec": "png", "frame_index": args.frame_index}

    pix_space = _norm_space(args.color_space)
    pix_range = _norm_range(args.color_range)
    vui_space = _norm_space(args.vui_color_space or args.color_space)
    vui_range = _norm_range(args.vui_color_range or args.color_range)
    order = _build_frame_order(args.frames, args.frame_index, args.drop_frame, args.swap_frames)
    base_y, base_u, base_v = _build_color_bars_yuv(args.width, args.height, pix_space, pix_range)
    if args.codec == "raw-yuv420p":
        raw_chunks = []
        for frame_idx in order:
            y = base_y.copy()
            _stamp_barcode_y(y, frame_idx, pix_range)
            raw_chunks.append(y.tobytes() + base_u.tobytes() + base_v.tobytes())
        args.out.write_bytes(b"".join(raw_chunks))
        return {
            "kind": "generate-video",
            "out": str(args.out),
            "codec": "raw-yuv420p",
            "frames": len(order),
            "color_space": pix_space,
            "color_range": pix_range,
        }

    with av.open(str(args.out), "w") as container:
        stream = container.add_stream(args.codec, rate=args.fps)
        stream.width = args.width
        stream.height = args.height
        stream.pix_fmt = "yuv420p"
        if args.codec == "libx264":
            stream.options = {"preset": "ultrafast", "crf": "16"}
        stream.codec_context.colorspace = COLOR_SPACE_CODE[vui_space]
        stream.codec_context.color_range = COLOR_RANGE_CODE[vui_range]
        stream.codec_context.color_primaries = COLOR_SPACE_CODE[vui_space]
        stream.codec_context.color_trc = COLOR_SPACE_CODE[vui_space]
        for pts_idx, frame_idx in enumerate(order):
            y = base_y.copy()
            _stamp_barcode_y(y, frame_idx, pix_range)
            u_plane, v_plane = (base_v, base_u) if pts_idx == args.corrupt_chroma_frame else (base_u, base_v)
            vf = _pack_yuv420_frame(y, u_plane, v_plane, pts_idx)
            for pkt in stream.encode(vf):
                container.mux(pkt)
        for pkt in stream.encode():
            container.mux(pkt)
    return {
        "kind": "generate-video",
        "out": str(args.out),
        "codec": args.codec,
        "frames": len(order),
        "color_space": pix_space,
        "color_range": pix_range,
    }


def _encode_av_sync_video_frame(
    vstream: av.VideoStream,
    v_idx: int,
    fps: int,
    events: list[float],
    pulse_s: float,
    white_y: np.ndarray,
    black_y: np.ndarray,
    neutral_uv: np.ndarray,
) -> list[av.Packet]:
    t_frame = v_idx / fps
    is_flash = any(ev - 1e-6 <= t_frame < ev + pulse_s - 1e-6 for ev in events)
    vf = _pack_yuv420_frame(white_y if is_flash else black_y, neutral_uv, neutral_uv, v_idx)
    return list(vstream.encode(vf))


def _encode_av_sync_audio_chunk(
    astream: av.AudioStream,
    pcm: np.ndarray,
    s0: int,
    chunk_n: int,
    sample_rate: int,
) -> list[av.Packet]:
    block = np.ascontiguousarray(pcm[s0 : s0 + chunk_n].reshape(1, -1))
    af = av.AudioFrame.from_ndarray(block, format="s16", layout="stereo")
    af.sample_rate = sample_rate
    af.time_base = Fraction(1, sample_rate)
    af.pts = s0
    return list(astream.encode(af))


def generate_av_sync(args: argparse.Namespace) -> dict:
    args.out.parent.mkdir(parents=True, exist_ok=True)
    events = [e for e in DEFAULT_SYNC_EVENTS if e + 0.15 < args.duration]
    pulse_s = 0.10
    total_frames = int(round(args.duration * args.fps))
    black_y = np.full((args.height, args.width), 16, dtype=np.uint8)
    white_y = np.full((args.height, args.width), 235, dtype=np.uint8)
    neutral_uv = np.full((args.height // 2, args.width // 2), 128, dtype=np.uint8)

    total_samples = int(round(args.duration * args.sample_rate))
    audio = np.zeros(total_samples, dtype=np.float64)
    for ev in events:
        offset_s = (args.audio_offset_ms + args.drift_ms_per_10s * (ev / 10.0)) / 1000.0
        s0 = max(0, int(round((ev + offset_s) * args.sample_rate)))
        s1 = min(total_samples, s0 + int(round(pulse_s * args.sample_rate)))
        if s1 > s0:
            tt = np.arange(s1 - s0, dtype=np.float64) / args.sample_rate
            audio[s0:s1] = 0.5 * np.sin(2.0 * np.pi * args.beep_hz * tt)
    pcm = np.clip(np.rint(np.stack([audio, audio], axis=1) * 32767.0), -32768, 32767).astype("<i2")

    with av.open(str(args.out), "w") as container:
        vstream = container.add_stream("ffv1", rate=args.fps)
        vstream.width, vstream.height, vstream.pix_fmt = args.width, args.height, "yuv420p"
        astream = container.add_stream("pcm_s16le", rate=args.sample_rate)
        astream.layout = "stereo"
        astream.time_base = Fraction(1, args.sample_rate)

        chunk_n = 1024
        v_idx = 0
        s0 = 0
        while v_idx < total_frames or s0 < total_samples:
            t_v = v_idx / args.fps if v_idx < total_frames else float("inf")
            t_a = s0 / args.sample_rate if s0 < total_samples else float("inf")
            if t_v <= t_a:
                for pkt in _encode_av_sync_video_frame(
                    vstream, v_idx, args.fps, events, pulse_s, white_y, black_y, neutral_uv
                ):
                    container.mux(pkt)
                v_idx += 1
            else:
                for pkt in _encode_av_sync_audio_chunk(astream, pcm, s0, chunk_n, args.sample_rate):
                    container.mux(pkt)
                s0 += chunk_n
        for pkt in vstream.encode():
            container.mux(pkt)
        for pkt in astream.encode():
            container.mux(pkt)

    return {"kind": "generate-av-sync", "out": str(args.out), "events": events}


def _patch_flv_fault(path: Path, mode: str) -> None:
    data = bytearray(path.read_bytes())
    pos = 13  # 9-byte FLV header + 4-byte PreviousTagSize0
    out = bytearray(data[:pos])
    v_nalu_idx = 0
    a_idx = 0
    while pos + 11 <= len(data):
        tag_type = data[pos]
        data_size = (data[pos + 1] << 16) | (data[pos + 2] << 8) | data[pos + 3]
        ts = (data[pos + 7] << 24) | (data[pos + 4] << 16) | (data[pos + 5] << 8) | data[pos + 6]
        end = pos + 11 + data_size + 4
        tag = bytearray(data[pos:end])
        if mode == "pts_lt_dts" and tag_type == 9 and data_size >= 5 and (tag[11] & 0x0F) == 7 and tag[12] == 1:
            if v_nalu_idx == 3:
                tag[13], tag[14], tag[15] = 0xFF, 0xFF, 0xCE  # -50 ms signed 24-bit CTS
            v_nalu_idx += 1
        elif mode == "audio_nonmono" and tag_type == 8 and data_size >= 2 and tag[12] == 1:
            if a_idx == 5:
                new_ts = max(0, ts - 40)
                tag[4], tag[5], tag[6], tag[7] = (
                    (new_ts >> 16) & 0xFF,
                    (new_ts >> 8) & 0xFF,
                    new_ts & 0xFF,
                    (new_ts >> 24) & 0xFF,
                )
            a_idx += 1
        out.extend(tag)
        pos = end
    path.write_bytes(bytes(out))


def _encode_container_video_packets(vstream: av.VideoStream, args: argparse.Namespace) -> list[av.Packet]:
    total_frames = max(2, int(round(args.duration * args.fps)))
    base_y, base_u, base_v = _build_color_bars_yuv(args.width, args.height, "bt709", "limited")
    burst_lo = total_frames // 3
    burst_hi = (2 * total_frames) // 3
    pkts: list[av.Packet] = []
    for i in range(total_frames):
        if args.inject_bitrate_burst and burst_lo <= i < burst_hi:
            rng = np.random.default_rng(1000 + i)
            y = rng.integers(16, 236, size=(args.height, args.width), dtype=np.uint8)
            u = rng.integers(16, 241, size=(args.height // 2, args.width // 2), dtype=np.uint8)
            v = rng.integers(16, 241, size=(args.height // 2, args.width // 2), dtype=np.uint8)
        else:
            y = base_y.copy()
            _stamp_barcode_y(y, i, "limited")
            u, v = base_u, base_v
        vf = _pack_yuv420_frame(y, u, v, i)
        pkts.extend(vstream.encode(vf))
    pkts.extend(vstream.encode())
    if args.drop_initial_keyframe and len(pkts) > 1:
        pkts = pkts[1:]
    if args.inject_nonmono_video_dts and len(pkts) >= 5:
        pkts[4].dts = pkts[3].dts
        pkts[4].pts = pkts[3].pts
    return pkts


def _make_audio_frame(
    codec: str,
    stereo: np.ndarray,
    pts: int,
    sample_rate: int,
    inject_nan: bool,
) -> av.AudioFrame:
    if codec == "aac":
        planar = np.ascontiguousarray(stereo.T.astype(np.float32))
        af = av.AudioFrame.from_ndarray(planar, format="fltp", layout="stereo")
    elif codec == "pcm_f32le":
        flt = np.ascontiguousarray(stereo.astype(np.float32).reshape(1, -1))
        if inject_nan and flt.shape[1] > 10:
            flt[0, 10] = np.float32(np.nan)
        af = av.AudioFrame.from_ndarray(flt, format="flt", layout="stereo")
    else:
        pcm = np.clip(np.rint(stereo * 32767.0), -32768, 32767).astype("<i2")
        af = av.AudioFrame.from_ndarray(np.ascontiguousarray(pcm.reshape(1, -1)), format="s16", layout="stereo")
    af.sample_rate = sample_rate
    af.time_base = Fraction(1, sample_rate)
    af.pts = pts
    return af


def _encode_container_audio_packets(
    astream: av.AudioStream,
    audio_codec: str,
    args: argparse.Namespace,
) -> list[av.Packet]:
    audio_dur = max(0.1, args.duration + args.audio_duration_delta_s)
    total_samples = int(round(audio_dur * args.sample_rate))
    t = np.arange(total_samples, dtype=np.float64) / args.sample_rate
    wave_sig = 0.5 * np.sin(2.0 * np.pi * 997.0 * t)
    stereo = np.stack([wave_sig, wave_sig], axis=1)
    chunk_n = 1024
    n_chunks = max(1, (total_samples + chunk_n - 1) // chunk_n)
    gap_samples = int(round(args.audio_pts_gap_ms * args.sample_rate / 1000.0))
    gap_chunk = n_chunks // 2
    pkts: list[av.Packet] = []
    for idx, s0 in enumerate(range(0, total_samples, chunk_n)):
        seg = stereo[s0 : s0 + chunk_n]
        if len(seg) == 0:
            continue
        pts = s0 + (gap_samples if gap_samples and idx >= gap_chunk else 0)
        af = _make_audio_frame(audio_codec, seg, pts, args.sample_rate, args.inject_audio_nan and idx == 2)
        pkts.extend(astream.encode(af))
    pkts.extend(astream.encode())
    return pkts


def _pkt_sort_time(pkt: av.Packet, bias_s: float = 0.0) -> float:
    tb = float(pkt.time_base or pkt.stream.time_base or Fraction(1, 1000))
    ts = pkt.dts if pkt.dts is not None else (pkt.pts if pkt.pts is not None else 0)
    return float(ts * tb) + bias_s


def generate_container(args: argparse.Namespace) -> dict:
    args.out.parent.mkdir(parents=True, exist_ok=True)
    audio_codec = "pcm_f32le" if args.inject_audio_nan else args.audio_codec
    mux_opts = {"max_interleave_delta": "1"} if args.interleave_skew_s > 0.0 else {}
    with av.open(str(args.out), "w", options=mux_opts) as container:
        vstream = container.add_stream(args.video_codec, rate=args.fps)
        vstream.width, vstream.height, vstream.pix_fmt = args.width, args.height, "yuv420p"
        if args.video_codec == "libx264":
            vstream.options = {
                "preset": "ultrafast",
                "crf": "20",
                "g": str(args.gop_size),
                "keyint_min": str(args.gop_size),
                "sc_threshold": "0",
                "bf": "0",
            }
        astream = container.add_stream(audio_codec, rate=args.sample_rate)
        astream.layout = "stereo"
        astream.time_base = Fraction(1, args.sample_rate)
        if audio_codec == "aac":
            astream.bit_rate = 128000

        vpkts = _encode_container_video_packets(vstream, args)
        apkts = _encode_container_audio_packets(astream, audio_codec, args)
        scheduled = [(_pkt_sort_time(p, -args.interleave_skew_s), 0, idx, p) for idx, p in enumerate(vpkts)]
        scheduled.extend((_pkt_sort_time(p, 0.0), 1, idx, p) for idx, p in enumerate(apkts))
        scheduled.sort(key=lambda item: (item[0], item[1], item[2]))
        for _, _, _, pkt in scheduled:
            container.mux_one(pkt)

    if args.inject_pts_lt_dts:
        _patch_flv_fault(args.out, "pts_lt_dts")
    if args.inject_nonmono_audio_dts:
        _patch_flv_fault(args.out, "audio_nonmono")
    return {"kind": "generate-container", "out": str(args.out), "video_packets": len(vpkts), "audio_packets": len(apkts)}


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _add_audio_parser(sub: argparse._SubParsersAction) -> None:
    p = sub.add_parser("audio", help="verify audio signal quality, clicks, dropouts, stereo and pitch")
    p.add_argument("path", type=Path)
    p.add_argument("--profile", choices=("lossless", "pcm", "lossy", "aac"), default="lossless")
    p.add_argument("--mode", choices=("dual-tone", "shared-tone", "mono"), default="dual-tone")
    p.add_argument("--freq-l", type=float, default=997.0)
    p.add_argument("--freq-r", type=float, default=1493.0)
    p.add_argument("--guard-s", type=float, default=0.5)
    p.add_argument("--min-snr-db", type=float, default=None)
    p.add_argument("--max-thdn-db", type=float, default=None)
    p.add_argument("--click-threshold", type=float, default=None)
    p.add_argument("--max-clicks", type=int, default=0)
    p.add_argument("--rms-tolerance-db", type=float, default=3.0)
    p.add_argument("--rms-hop-ms", type=float, default=10.0)
    p.add_argument("--min-separation-db", type=float, default=30.0)
    p.add_argument("--max-lr-lag-samples", type=int, default=0)
    p.add_argument("--max-pitch-error-hz", type=float, default=0.5)
    p.add_argument("--raw-pcm", action="store_true")
    p.add_argument("--sample-rate", type=int, default=48000)
    p.add_argument("--channels", type=int, default=2)
    p.add_argument("--sample-fmt", choices=("s16le", "f32le"), default="s16le")


def _add_video_parser(sub: argparse._SubParsersAction) -> None:
    p = sub.add_parser("video", help="verify video color bars, VUI tags, barcode, PTS pacing, PSNR and SSIM")
    p.add_argument("path", type=Path)
    p.add_argument("--profile", choices=("lossless", "lossy"), default="lossless")
    p.add_argument("--fps", type=float, default=None)
    p.add_argument("--expect-color-space", default="bt709")
    p.add_argument("--expect-color-range", default="limited")
    p.add_argument("--expect-color-primaries", default="bt709")
    p.add_argument("--expect-color-trc", default="bt709")
    p.add_argument("--no-check-vui", action="store_true")
    p.add_argument("--expect-color-bars", action=argparse.BooleanOptionalAction, default=True)
    p.add_argument("--max-lsb-error", type=float, default=4.0)
    p.add_argument("--max-drop-dup-ratio", type=float, default=0.01)
    p.add_argument("--max-pts-drift-ratio", type=float, default=0.02)
    p.add_argument("--max-jitter-ratio", type=float, default=0.5)
    p.add_argument("--min-psnr-db", type=float, default=None)
    p.add_argument("--min-ssim", type=float, default=0.96)


def _add_av_sync_parser(sub: argparse._SubParsersAction) -> None:
    p = sub.add_parser("av-sync", help="verify irregular white-flash + 1 kHz beep A/V offset and drift")
    p.add_argument("path", type=Path)
    p.add_argument("--beep-hz", type=float, default=1000.0)
    p.add_argument("--max-offset-ms", type=float, default=35.0)
    p.add_argument("--max-drift-ms-per-10s", type=float, default=2.0)
    p.add_argument("--min-events", type=int, default=3)


def _add_container_parser(sub: argparse._SubParsersAction) -> None:
    p = sub.add_parser("container", help="verify file-order packet DTS/PTS, keyframes, GOP, bitrate, interleave, and audio PTS")
    p.add_argument("path", type=Path)
    p.add_argument("--packet-json", action="store_true")
    p.add_argument("--require-initial-keyframe", action=argparse.BooleanOptionalAction, default=True)
    p.add_argument("--max-gop-frames", type=int, default=300)
    p.add_argument("--max-gop-s", type=float, default=10.0)
    p.add_argument("--min-bitrate-kbps", type=float, default=None)
    p.add_argument("--max-bitrate-kbps", type=float, default=None)
    p.add_argument("--bitrate-scope", choices=("video", "total"), default="video")
    p.add_argument("--max-peak-bitrate-ratio", type=float, default=None)
    p.add_argument("--max-interleave-skew-s", type=float, default=0.5)
    p.add_argument("--max-duration-delta-s", type=float, default=0.5)
    p.add_argument("--max-audio-pts-gap-ms", type=float, default=5.0)
    p.add_argument("--no-decode-audio", action="store_true")


def _add_generate_parser(sub: argparse._SubParsersAction) -> None:
    gen = sub.add_parser("generate", help="generate reference audio, video, or A/V sync calibration fixtures")
    gsub = gen.add_subparsers(dest="gen_cmd", required=True)

    ga = gsub.add_parser("audio")
    ga.add_argument("out", type=Path)
    ga.add_argument("--mode", choices=("dual-tone", "shared-tone"), default="dual-tone")
    ga.add_argument("--sample-rate", type=int, default=48000)
    ga.add_argument("--duration", type=float, default=2.0)
    ga.add_argument("--amplitude", type=float, default=0.7)
    ga.add_argument("--freq-l", type=float, default=997.0)
    ga.add_argument("--freq-r", type=float, default=1493.0)
    ga.add_argument("--format", choices=("wav", "raw-s16le", "raw-f32le", "aac"), default="wav")

    gv = gsub.add_parser("video")
    gv.add_argument("out", type=Path)
    gv.add_argument("--width", type=int, default=320)
    gv.add_argument("--height", type=int, default=240)
    gv.add_argument("--fps", type=int, default=30)
    gv.add_argument("--frames", type=int, default=30)
    gv.add_argument("--color-space", choices=("bt709", "bt601"), default="bt709")
    gv.add_argument("--color-range", choices=("limited", "full"), default="limited")
    gv.add_argument("--vui-color-space", default=None)
    gv.add_argument("--vui-color-range", default=None)
    gv.add_argument("--codec", choices=("ffv1", "libx264", "rawvideo", "raw-yuv420p", "png"), default="ffv1")
    gv.add_argument("--frame-index", type=int, default=0)
    gv.add_argument("--drop-frame", type=int, default=None)
    gv.add_argument("--swap-frames", default=None)
    gv.add_argument("--corrupt-chroma-frame", type=int, default=None)

    gs = gsub.add_parser("av-sync")
    gs.add_argument("out", type=Path)
    gs.add_argument("--width", type=int, default=160)
    gs.add_argument("--height", type=int, default=90)
    gs.add_argument("--fps", type=int, default=30)
    gs.add_argument("--duration", type=float, default=4.0)
    gs.add_argument("--sample-rate", type=int, default=48000)
    gs.add_argument("--beep-hz", type=float, default=1000.0)
    gs.add_argument("--audio-offset-ms", type=float, default=0.0)
    gs.add_argument("--drift-ms-per-10s", type=float, default=0.0)

    gc = gsub.add_parser("container")
    gc.add_argument("out", type=Path)
    gc.add_argument("--width", type=int, default=160)
    gc.add_argument("--height", type=int, default=120)
    gc.add_argument("--fps", type=int, default=30)
    gc.add_argument("--duration", type=float, default=2.0)
    gc.add_argument("--sample-rate", type=int, default=48000)
    gc.add_argument("--video-codec", choices=("libx264", "ffv1"), default="libx264")
    gc.add_argument("--audio-codec", choices=("pcm_s16le", "pcm_f32le", "aac"), default="pcm_s16le")
    gc.add_argument("--gop-size", type=int, default=15)
    gc.add_argument("--drop-initial-keyframe", action="store_true")
    gc.add_argument("--interleave-skew-s", type=float, default=0.0)
    gc.add_argument("--audio-duration-delta-s", type=float, default=0.0)
    gc.add_argument("--audio-pts-gap-ms", type=float, default=0.0)
    gc.add_argument("--inject-audio-nan", action="store_true")
    gc.add_argument("--inject-pts-lt-dts", action="store_true")
    gc.add_argument("--inject-nonmono-video-dts", action="store_true")
    gc.add_argument("--inject-nonmono-audio-dts", action="store_true")
    gc.add_argument("--inject-bitrate-burst", action="store_true")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    _add_audio_parser(sub)
    _add_video_parser(sub)
    _add_av_sync_parser(sub)
    _add_container_parser(sub)
    _add_generate_parser(sub)
    b = sub.add_parser("batch", help="run a JSON list of CLI commands in one process")
    b.add_argument("manifest", help="path to JSON manifest or '-' for stdin")
    return parser


def dispatch(argv: list[str]) -> tuple[int, dict]:
    args = build_parser().parse_args(argv)
    if args.cmd == "audio":
        res = verify_audio(args)
        return (0 if res["passed"] else 1), res
    if args.cmd == "video":
        res = verify_video(args)
        return (0 if res["passed"] else 1), res
    if args.cmd == "av-sync":
        res = verify_av_sync(args)
        return (0 if res["passed"] else 1), res
    if args.cmd == "container":
        res = verify_container(args)
        return (0 if res["passed"] else 1), res
    if args.cmd == "generate":
        handlers = {
            "audio": generate_audio,
            "video": generate_video,
            "av-sync": generate_av_sync,
            "container": generate_container,
        }
        return 0, handlers[args.gen_cmd](args)
    raise ValueError(f"unsupported command: {args.cmd}")


def _run_batch(manifest: str) -> int:
    raw = sys.stdin.read() if manifest == "-" else Path(manifest).read_text(encoding="utf-8")
    commands = json.loads(raw)
    results = []
    for cmd_argv in commands:
        rc, res = dispatch(cmd_argv)
        results.append({"returncode": rc, "result": res})
    print(json.dumps(results))
    return 0


def main(argv: list[str]) -> int:
    if argv and argv[0] == "batch":
        args = build_parser().parse_args(argv)
        return _run_batch(args.manifest)
    rc, res = dispatch(argv)
    print(json.dumps(res))
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
