#!/usr/bin/env -S uv run --script
"""Fast Gate self-tests for ci/media_signal_verify.py (#8118).

Usage:
    uv run ci/test_media_signal_verify.py
    uv run --no-project python -m unittest ci/test_media_signal_verify.py

Uses only the Python standard library (ci/test_ci_tests_stdlib_only.py) and
exercises ci/media_signal_verify.py through `uv run --no-project --script`.
"""
from __future__ import annotations

import array
import json
import math
import os
import shutil
import subprocess
import tempfile
import unittest
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "ci" / "media_signal_verify.py"
UV = shutil.which("uv")
SAMPLE_RATE = 48000


def _clean_env() -> dict[str, str]:
    return {k: v for k, v in os.environ.items() if k != "VIRTUAL_ENV"}


def _run_verifier(argv: list[str], stdin_data: str | None = None) -> subprocess.CompletedProcess[str]:
    if not SCRIPT.is_file():
        raise AssertionError(f"missing verifier script: {SCRIPT}")
    return subprocess.run(
        [UV or "uv", "run", "--no-project", "--script", str(SCRIPT), *argv],
        cwd=ROOT,
        input=stdin_data,
        capture_output=True,
        text=True,
        env=_clean_env(),
    )


def _run_batch(commands: list[list[str]]) -> list[dict]:
    proc = _run_verifier(["batch", "-"], stdin_data=json.dumps(commands))
    if proc.returncode != 0:
        raise AssertionError(f"batch failed (rc={proc.returncode}): {proc.stderr}\n{proc.stdout}")
    return json.loads(proc.stdout)


def _synth_stereo_samples(
    freq_l: float,
    freq_r: float,
    duration_s: float = 2.0,
    amplitude: float = 0.7,
    rate: int = SAMPLE_RATE,
) -> tuple[list[float], list[float]]:
    n = int(round(duration_s * rate))
    wl = 2.0 * math.pi * freq_l / rate
    wr = 2.0 * math.pi * freq_r / rate
    left = [amplitude * math.sin(wl * i) for i in range(n)]
    right = [amplitude * math.sin(wr * i) for i in range(n)]
    return left, right


def _write_wav_s16(path: Path, left: list[float], right: list[float], rate: int = SAMPLE_RATE) -> None:
    interleaved = array.array("h")
    scale = 32767.0
    for l_val, r_val in zip(left, right):
        li = max(-32768, min(32767, int(round(l_val * scale))))
        ri = max(-32768, min(32767, int(round(r_val * scale))))
        interleaved.append(li)
        interleaved.append(ri)
    with wave.open(str(path), "wb") as wav:
        wav.setnchannels(2)
        wav.setsampwidth(2)
        wav.setframerate(rate)
        wav.writeframes(interleaved.tobytes())


def _build_audio_fixtures(tmp: Path) -> dict[str, Path]:
    paths: dict[str, Path] = {}
    left, right = _synth_stereo_samples(997.0, 1493.0)
    paths["clean_dual"] = tmp / "clean_dual.wav"
    _write_wav_s16(paths["clean_dual"], left, right)

    click_l = list(left)
    click_l[SAMPLE_RATE] = max(-0.99, min(0.99, click_l[SAMPLE_RATE] + 0.35))
    paths["click"] = tmp / "click.wav"
    _write_wav_s16(paths["click"], click_l, right)

    clip_l = [max(-0.45, min(0.45, s * 2.5)) for s in left]
    clip_r = [max(-0.45, min(0.45, s * 2.5)) for s in right]
    paths["clipped"] = tmp / "clipped.wav"
    _write_wav_s16(paths["clipped"], clip_l, clip_r)

    drop_l = list(left)
    drop_start = SAMPLE_RATE
    drop_len = int(0.015 * SAMPLE_RATE)
    for i in range(drop_start, drop_start + drop_len):
        drop_l[i] = 0.0
    paths["dropout"] = tmp / "dropout.wav"
    _write_wav_s16(paths["dropout"], drop_l, right)

    mono = [0.5 * (lv + rv) for lv, rv in zip(left, right)]
    paths["mono_collapse"] = tmp / "mono_collapse.wav"
    _write_wav_s16(paths["mono_collapse"], mono, mono)

    warp_l, warp_r = _synth_stereo_samples(997.0 * 1.01, 1493.0 * 1.01)
    paths["pitch_warp"] = tmp / "pitch_warp.wav"
    _write_wav_s16(paths["pitch_warp"], warp_l, warp_r)

    shared_l, shared_r = _synth_stereo_samples(997.0, 997.0)
    paths["clean_shared"] = tmp / "clean_shared.wav"
    _write_wav_s16(paths["clean_shared"], shared_l, shared_r)

    skew_r = [0.0, 0.0] + shared_r[:-2]
    paths["lr_skew"] = tmp / "lr_skew.wav"
    _write_wav_s16(paths["lr_skew"], shared_l, skew_r)
    return paths


def _assert_fails_with(case: unittest.TestCase, entry: dict, keywords: tuple[str, ...]) -> None:
    case.assertEqual(entry["returncode"], 1, f"expected failure rc=1, got {entry}")
    result = entry["result"]
    case.assertFalse(result["passed"], f"expected passed=False, got {result}")
    joined = " | ".join(result.get("failures", [])).lower()
    case.assertTrue(
        any(kw in joined for kw in keywords),
        f"expected failure diagnostic mentioning one of {keywords}, got: {result.get('failures')}",
    )


@unittest.skipUnless(UV, "uv is required")
class MediaSignalVerifyTests(unittest.TestCase):
    maxDiff = None

    @classmethod
    def setUpClass(cls) -> None:
        cls._tmp_ctx = tempfile.TemporaryDirectory(prefix="media-signal-verify-")
        cls.addClassCleanup(cls._tmp_ctx.cleanup)
        cls.tmp = Path(cls._tmp_ctx.name)
        cls.audio = _build_audio_fixtures(cls.tmp)
        cls.results = cls._generate_and_verify_batch()

    @classmethod
    def _generate_and_verify_batch(cls) -> dict[str, dict]:
        t = cls.tmp
        specs: list[tuple[str, list[str]]] = [
            ("gen_raw_pcm", ["generate", "audio", str(t / "ref.pcm"), "--format", "raw-s16le", "--duration", "2.0"]),
            ("gen_aac", ["generate", "audio", str(t / "clean.m4a"), "--format", "aac", "--duration", "2.0"]),
            ("gen_video_lossless", ["generate", "video", str(t / "clean_lossless.mkv"), "--codec", "ffv1", "--frames", "30"]),
            ("gen_video_lossy", ["generate", "video", str(t / "clean_lossy.mkv"), "--codec", "libx264", "--frames", "30"]),
            ("gen_video_png", ["generate", "video", str(t / "ref_frame.png"), "--codec", "png", "--frame-index", "42"]),
            ("gen_video_bt601", [
                "generate", "video", str(t / "bt601_swap.mkv"), "--codec", "ffv1", "--frames", "12",
                "--color-space", "bt601", "--vui-color-space", "bt709",
            ]),
            ("gen_video_range_crush", [
                "generate", "video", str(t / "range_crush.mkv"), "--codec", "ffv1", "--frames", "12",
                "--color-range", "full", "--vui-color-range", "limited",
            ]),
            ("gen_video_drop", [
                "generate", "video", str(t / "dropped.mkv"), "--codec", "ffv1", "--frames", "30",
                "--drop-frame", "15",
            ]),
            ("gen_video_reorder", [
                "generate", "video", str(t / "reordered.mkv"), "--codec", "ffv1", "--frames", "20",
                "--swap-frames", "10,11",
            ]),
            ("gen_av_clean", ["generate", "av-sync", str(t / "av_clean.mkv"), "--duration", "4.0"]),
            ("gen_av_offset", [
                "generate", "av-sync", str(t / "av_offset_60ms.mkv"), "--duration", "4.0",
                "--audio-offset-ms", "60.0",
            ]),
            ("gen_av_drift", [
                "generate", "av-sync", str(t / "av_drift.mkv"), "--duration", "5.0",
                "--drift-ms-per-10s", "10.0",
            ]),
            # Audio checks
            ("audio_clean_shared", ["audio", str(cls.audio["clean_shared"]), "--mode", "shared-tone"]),
            ("audio_raw_pcm", ["audio", str(t / "ref.pcm"), "--raw-pcm", "--sample-rate", "48000", "--channels", "2"]),
            ("audio_clean_aac", ["audio", str(t / "clean.m4a"), "--profile", "lossy"]),
            ("audio_click", ["audio", str(cls.audio["click"])]),
            ("audio_clipped", ["audio", str(cls.audio["clipped"])]),
            ("audio_dropout", ["audio", str(cls.audio["dropout"])]),
            ("audio_lr_skew", ["audio", str(cls.audio["lr_skew"]), "--mode", "shared-tone"]),
            ("audio_mono_collapse", ["audio", str(cls.audio["mono_collapse"])]),
            ("audio_pitch_warp", ["audio", str(cls.audio["pitch_warp"])]),
            # Video checks
            ("video_lossy", ["video", str(t / "clean_lossy.mkv"), "--profile", "lossy"]),
            ("video_png", ["video", str(t / "ref_frame.png"), "--profile", "lossless", "--no-check-vui"]),
            ("video_bt601_swap", ["video", str(t / "bt601_swap.mkv"), "--profile", "lossless"]),
            ("video_range_crush", ["video", str(t / "range_crush.mkv"), "--profile", "lossless"]),
            ("video_dropped", ["video", str(t / "dropped.mkv"), "--profile", "lossless"]),
            ("video_reordered", ["video", str(t / "reordered.mkv"), "--profile", "lossless"]),
            # A/V sync negative checks
            ("av_offset_60ms", ["av-sync", str(t / "av_offset_60ms.mkv")]),
            ("av_drift", ["av-sync", str(t / "av_drift.mkv")]),
        ]
        outputs = _run_batch([cmd for _, cmd in specs])
        return {name: entry for (name, _), entry in zip(specs, outputs)}

    def test_cli_clean_audio_video_and_av_sync(self) -> None:
        audio_proc = _run_verifier(["audio", str(self.audio["clean_dual"])])
        self.assertEqual(audio_proc.returncode, 0, audio_proc.stdout + audio_proc.stderr)
        audio_res = json.loads(audio_proc.stdout)
        self.assertTrue(audio_res["passed"])
        self.assertGreaterEqual(audio_res["stereo_separation_db"], 30.0)
        for ch in audio_res["per_channel"]:
            self.assertGreaterEqual(ch["snr_db"], 70.0)
            self.assertLessEqual(ch["thdn_db"], -65.0)
            self.assertEqual(ch["click_count"], 0)
            self.assertEqual(ch["dropout_windows"], 0)
            self.assertLess(ch["pitch_error_hz"], 0.5)

        video_proc = _run_verifier(["video", str(self.tmp / "clean_lossless.mkv"), "--profile", "lossless"])
        self.assertEqual(video_proc.returncode, 0, video_proc.stdout + video_proc.stderr)
        video_res = json.loads(video_proc.stdout)
        self.assertTrue(video_res["passed"])
        self.assertEqual(video_res["vui"]["color_space"], "bt709")
        self.assertEqual(video_res["vui"]["color_range"], "limited")
        self.assertLessEqual(video_res["color_bars"]["max_yuv_lsb_error"], 4.0)
        self.assertEqual(video_res["barcode"]["out_of_order"], 0)
        self.assertEqual(video_res["barcode"]["drops"], 0)
        self.assertGreaterEqual(video_res["quality"]["min_psnr_db"], 50.0)
        self.assertGreaterEqual(video_res["quality"]["min_ssim"], 0.96)

        av_proc = _run_verifier(["av-sync", str(self.tmp / "av_clean.mkv")])
        self.assertEqual(av_proc.returncode, 0, av_proc.stdout + av_proc.stderr)
        av_res = json.loads(av_proc.stdout)
        self.assertTrue(av_res["passed"])
        self.assertLessEqual(abs(av_res["av_offset_ms"]), 35.0)
        self.assertLess(abs(av_res["drift_ms_per_10s"]), 2.0)

    def test_clean_shared_raw_pcm_aac_lossy_video_and_png(self) -> None:
        shared = self.results["audio_clean_shared"]
        self.assertEqual(shared["returncode"], 0, shared)
        self.assertEqual(shared["result"]["lr_lag_samples"], 0)

        raw = self.results["audio_raw_pcm"]
        self.assertEqual(raw["returncode"], 0, raw)
        self.assertTrue(raw["result"]["passed"])

        aac = self.results["audio_clean_aac"]
        self.assertEqual(aac["returncode"], 0, aac)
        self.assertTrue(aac["result"]["passed"])

        lossy = self.results["video_lossy"]
        self.assertEqual(lossy["returncode"], 0, lossy)
        self.assertGreaterEqual(lossy["result"]["quality"]["min_psnr_db"], 38.0)
        self.assertGreaterEqual(lossy["result"]["quality"]["min_ssim"], 0.96)

        png = self.results["video_png"]
        self.assertEqual(png["returncode"], 0, png)
        self.assertEqual(png["result"]["barcode"]["decoded_count"], 1)

    def test_audio_negative_click(self) -> None:
        _assert_fails_with(self, self.results["audio_click"], ("click", "discontinuity", "d2"))

    def test_audio_negative_hard_clipping(self) -> None:
        _assert_fails_with(self, self.results["audio_clipped"], ("thd+n", "clip", "distortion"))

    def test_audio_negative_15ms_dropout(self) -> None:
        _assert_fails_with(self, self.results["audio_dropout"], ("dropout", "rms"))

    def test_audio_negative_lr_2_sample_skew(self) -> None:
        entry = self.results["audio_lr_skew"]
        _assert_fails_with(self, entry, ("lag", "skew"))
        self.assertEqual(abs(entry["result"]["lr_lag_samples"]), 2)

    def test_audio_negative_stereo_to_mono_collapse(self) -> None:
        entry = self.results["audio_mono_collapse"]
        _assert_fails_with(self, entry, ("separation", "mono", "crosstalk"))
        self.assertLess(entry["result"]["stereo_separation_db"], 30.0)

    def test_audio_negative_pitch_warp(self) -> None:
        _assert_fails_with(self, self.results["audio_pitch_warp"], ("pitch", "freq"))

    def test_video_negative_bt601_bt709_swap(self) -> None:
        _assert_fails_with(self, self.results["video_bt601_swap"], ("color", "lsb", "matrix", "bt709"))

    def test_video_negative_limited_full_range_crush(self) -> None:
        _assert_fails_with(self, self.results["video_range_crush"], ("range", "lsb", "color"))

    def test_video_negative_dropped_and_reordered_frames(self) -> None:
        _assert_fails_with(self, self.results["video_dropped"], ("drop", "duplicate"))
        _assert_fails_with(self, self.results["video_reordered"], ("out-of-order", "order", "reorder"))

    def test_av_sync_negative_offset_and_drift(self) -> None:
        offset = self.results["av_offset_60ms"]
        _assert_fails_with(self, offset, ("offset", "sync"))
        self.assertGreater(abs(offset["result"]["av_offset_ms"]), 35.0)

        drift = self.results["av_drift"]
        _assert_fails_with(self, drift, ("drift", "slope"))


if __name__ == "__main__":
    unittest.main()
