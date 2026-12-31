#!/usr/bin/env -S uv run --script
"""Write the media_open fuzz target's seed corpus (#7691).

Small valid files from the host's ffmpeg (each format the media source opens:
Matroska, MP4, WebM, MPEG-TS, GIF, WAV, Ogg), then damaged copies of each:
truncated, header bytes flipped and a zeroed middle. Every seed starts with
the mode byte media_open reads (rust/obs-media-playback/fuzz/fuzz_targets/
media_open.rs); the seeds cover the streamed and the cached path.
"""
from __future__ import annotations

import argparse
import subprocess
import tempfile
from pathlib import Path

# name -> ffmpeg output arguments; 32x32, under a second, so a seed stays a
# few kilobytes.
VIDEO = ["-f", "lavfi", "-i", "testsrc2=size=32x32:rate=10:duration=0.6"]
# Stereo: planar decoders (AAC, Vorbis, Opus) give two planes.
AUDIO = ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=8000:duration=0.6", "-ac", "2"]
SOURCES = {
    "h264_aac.mkv": VIDEO + AUDIO + ["-c:v", "libx264", "-g", "3", "-c:a", "aac", "-b:a", "16k"],
    "h264.mp4": VIDEO + ["-c:v", "libx264", "-g", "3", "-movflags", "+faststart"],
    "vp9_opus.webm": VIDEO + AUDIO + ["-c:v", "libvpx-vp9", "-c:a", "libopus", "-b:a", "16k"],
    "mpeg2_mp2.ts": VIDEO + AUDIO + ["-c:v", "mpeg2video", "-c:a", "mp2", "-b:a", "32k"],
    "anim.gif": VIDEO,
    "pcm.wav": AUDIO + ["-c:a", "pcm_s16le"],
    "vorbis.ogg": AUDIO + ["-c:a", "libvorbis"],
}
# mode bits (media_open.rs): 1 cached, 2 measure duration, 4 preload,
# 8 seek, 16 loop, 32 double speed.
MODES = [0, 1, 2 | 4, 1 | 8, 16 | 32]


def damaged(data: bytes) -> dict[str, bytes]:
    flipped = bytearray(data)
    for i in range(4, min(len(flipped), 64), 7):
        flipped[i] ^= 0xFF
    zeroed = bytearray(data)
    mid = len(zeroed) // 2
    zeroed[mid:mid + 256] = bytes(len(zeroed[mid:mid + 256]))
    return {"ok": data, "trunc": data[: len(data) * 2 // 3], "head": data[:48],
            "flip": bytes(flipped), "zero": bytes(zeroed)}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="corpus directory to write into")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    written = 0
    with tempfile.TemporaryDirectory() as tmp:
        for name, flags in SOURCES.items():
            path = Path(tmp) / name
            result = subprocess.run(["ffmpeg", "-v", "error", "-y", *flags, "-shortest", str(path)],
                                    capture_output=True, text=True, check=False)
            if result.returncode != 0:
                print(f"seeds: skipped {name}: {result.stderr.strip()}")
                continue
            for kind, data in damaged(path.read_bytes()).items():
                for mode in MODES:
                    (args.out / f"{path.stem}-{kind}-m{mode}{path.suffix}").write_bytes(bytes([mode]) + data)
                    written += 1
    print(f"seeds: {written} files in {args.out}")
    return 0 if written else 1


if __name__ == "__main__":
    raise SystemExit(main())
