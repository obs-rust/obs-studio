#!/usr/bin/env -S uv run --script
"""Records what obs-ffmpeg would send its helper: one .pipe per video codec.

    uv run record.py OUT_DIRECTORY TEMPORARY_DIRECTORY

Needs ffmpeg (libx264, libx265) and ffprobe. The message layout is
`struct ffm_packet_info` in plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h.
"""

from __future__ import annotations

import json
import struct
import subprocess
import sys
from pathlib import Path

FPS_NUM, FPS_DEN, RATE = 30000, 1001, 48000
VIDEO, AUDIO = 0, 1
ENCODERS = {
    "h264": ["libx264", "-x264-params", "keyint=15:bframes=2:scenecut=0"],
    "hevc": ["libx265", "-x265-params", "keyint=15:bframes=2:scenecut=0:info=0:log-level=none"],
}


def from_dump(text: str) -> bytes:
    """The bytes of ffprobe's hex dump."""
    lines = (line.split(": ", 1)[1][:40] for line in text.strip().splitlines())
    return b"".join(bytes.fromhex(line.replace(" ", "")) for line in lines)


def message(kind: int, pts: int, dts: int, data: bytes, keyframe: bool) -> bytes:
    return struct.pack("=qqIIIB3x", pts, dts, len(data), 0, kind, keyframe) + data


def encode(encoder: list[str], nut: Path) -> dict:
    inputs = ["-f", "lavfi", "-i", f"testsrc2=s=128x96:r={FPS_NUM}/{FPS_DEN}:d=2"]
    inputs += ["-f", "lavfi", "-i", f"sine=f=440:r={RATE}:d=2", "-ac", "2"]
    video = ["-c:v", *encoder, "-pix_fmt", "yuv420p", "-preset", "veryfast", "-crf", "40"]
    audio = ["-c:a", "aac", "-b:a", "32k", "-flags", "+global_header+bitexact"]
    subprocess.run(["ffmpeg", "-v", "error", "-y", *inputs, *video, *audio, str(nut)], check=True)
    show = ["-show_packets", "-show_streams", "-show_data", "-of", "json"]
    probe = subprocess.run(["ffprobe", "-v", "error", *show, str(nut)], check=True, capture_output=True)
    return json.loads(probe.stdout)


def record(probe: dict) -> bytes:
    headers = {stream["codec_type"]: from_dump(stream["extradata"]) for stream in probe["streams"]}
    packets = probe["packets"]
    frames = [
        round(float(packet["pts_time"]) * FPS_NUM / FPS_DEN) for packet in packets if packet["codec_type"] == "video"
    ]
    # B-frames: decoding starts this many frames before the first one shows.
    delay = max(number - frame for number, frame in enumerate(frames))
    messages, number = [], 0
    for packet in packets:
        if packet["codec_type"] == "video":
            kind, pts, dts, rate = VIDEO, frames[number] * FPS_DEN, (number - delay) * FPS_DEN, FPS_NUM
            number += 1
        else:
            # The encoder's 1024 samples of priming come first.
            pts = round(float(packet["pts_time"]) * RATE) + 1024
            kind, dts, rate = AUDIO, pts, RATE
        messages.append((dts / rate, message(kind, pts, dts, from_dump(packet["data"]), "K" in packet["flags"])))
    messages.sort(key=lambda entry: entry[0])
    start = message(VIDEO, 0, 0, headers["video"], False) + message(AUDIO, 0, 0, headers["audio"], False)
    return start + b"".join(data for _, data in messages)


def main() -> None:
    out, temporary = map(Path, sys.argv[1:3])
    for name, encoder in ENCODERS.items():
        (out / f"{name}-aac.pipe").write_bytes(record(encode(encoder, temporary / f"{name}.nut")))


if __name__ == "__main__":
    main()
