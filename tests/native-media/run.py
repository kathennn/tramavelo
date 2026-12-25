#!/usr/bin/env python3
"""Opt-in CLI integration checks. FFmpeg is a separate test oracle, never on CLI PATH."""
import array
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import wave
import zlib


def run(*args, env=None, cwd=None, error=None):
    job = subprocess.run(args, env=env, cwd=cwd, capture_output=True, check=False, timeout=120)
    stderr = job.stderr.decode(errors="replace")
    if error is None:
        assert job.returncode == 0, (args, stderr)
    else:
        assert job.returncode != 0 and error in stderr, (args, stderr)
    return job.stdout


def png(path, width, height, top, bottom):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    size = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    rows = (b"\0" + bytes(top) * width) * (height // 4)
    rows += (b"\0" + bytes(bottom) * width) * (height - height // 4)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", size) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def pcm(path, rate, length, cue):
    values = array.array("h", (int(16384 * math.sin(2 * math.pi * 1000 * i / rate))
                               if cue <= i < cue + rate // 10 else 0 for i in range(length)))
    if sys.byteorder != "little":
        values.byteswap()
    with wave.open(str(path), "wb") as wav:
        wav.setparams((1, 2, rate, 0, "NONE", "none"))
        wav.writeframes(values.tobytes())


def close(rgb, target, tolerance):
    return all(abs(a - b) <= tolerance for a, b in zip(rgb, target, strict=True))


def main(root, cli_bin):
    ffmpeg = shutil.which("ffmpeg")
    ffprobe = shutil.which("ffprobe")
    assert ffmpeg and ffprobe, "test oracle needs FFmpeg and ffprobe"
    empty = root / "empty-path"
    empty.mkdir()

    def cli(*args, error=None):
        return run(cli_bin, *args, env={**os.environ, "PATH": str(empty)}, cwd=root, error=error)

    def ff(*args):
        return run(ffmpeg, "-nostdin", "-v", "error", "-xerror", "-threads", "1", *args, cwd=root)

    def probe(path, *args):
        return json.loads(run(ffprobe, "-v", "error", *args, "-of", "json", path, cwd=root))

    frames = root / "frames"
    frames.mkdir()
    dark, light, bar = (24, 44, 68), (230, 230, 230), (200, 154, 76)
    for i in range(30):
        png(frames / f"frame-{i:06d}.png", 720, 1280, dark if i < 15 else light, bar)
    pcm(root / "score.wav", 48000, 48000, 24000)
    vid = ("video", "frames", "--media", "native", "--fps", "30", "--format", "json")
    for target, audio in (("silent.mp4", ()), ("score.mp4", ("--audio", "score.wav"))):
        report = json.loads(cli(*vid, "--output", target, *audio))
        assert report["media_backend"] == "native" and report["count"] == 30 and report["duration_seconds"] == 1
        streams = probe(target, "-count_frames", "-show_streams")["streams"]
        assert len(streams) == 1 + bool(audio)
        video = streams[0]
        assert (video["codec_name"], video["profile"], video["pix_fmt"]) == ("h264", "Constrained Baseline", "yuv420p")
        assert (video["width"], video["height"], video["avg_frame_rate"], video["nb_read_frames"]) == (720, 1280, "30/1", "30")
        assert abs(float(video["duration"]) - 1) < 1e-6
        if audio:
            sound = streams[1]
            assert (sound["codec_name"], sound["profile"], sound["sample_rate"], sound["channels"]) == ("aac", "LC", "48000", 1)
            assert abs(float(sound["start_time"])) < 1e-6 and abs(float(sound["duration"]) - 1) < 1e-6

    raw = ff("-i", "score.mp4", "-vf", "select=eq(n\\,14)+eq(n\\,15)", "-an", "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-threads", "1", "-f", "rawvideo", "pipe:1")
    size = 720 * 1280 * 3
    assert len(raw) == 2 * size
    assert close(raw[:3], dark, 7) and close(raw[size:size+3], light, 7)
    assert close(raw[size-3:size], bar, 7)
    sound = ff("-i", "score.mp4", "-map", "0:a:0", "-f", "f32le", "pipe:1")
    samples = [x for (x,) in struct.iter_unpack("<f", sound)]
    onset = next(j for j in range(0, len(samples), 48) if math.sqrt(sum(x*x for x in samples[j:j+48])/48) > 0.1)
    assert abs(onset - 24000) <= 96, onset
    print(f"Oracle: 720x1280, 30 frames at 30 fps, 1.000 s; audio cue at {onset/48000:.3f} s (video frame 15)")

    cli("video", "frames", "--fps", "30", "--count", "1", "--output", "default.mp4", error="ffmpeg not found on PATH")
    assert not (root / "default.mp4").exists()

    # Open a fresh output only after every native validation step passed.
    # Cut audio inside the data payload without changing its declared duration.
    (root / "broken.wav").write_bytes((root / "score.wav").read_bytes()[:-16])
    original = (root / "silent.mp4").read_bytes()
    cli(*vid, "--output", "silent.mp4", "--overwrite", "--audio", "broken.wav", error="read enough bytes")
    assert (root / "silent.mp4").read_bytes() == original
    alias = root / "alias.mp4"
    alias.write_bytes((root / "score.wav").read_bytes())
    cli(*vid, "--output", alias.name, "--overwrite", "--audio", alias.name, error="aliases input")
    assert alias.read_bytes() == (root / "score.wav").read_bytes()
    cli(*vid, "--output", "subtitle.mp4", "--subtitles", "missing.srt", error="--subtitles is not supported")
    assert not (root / "subtitle.mp4").exists()
    assert not list(root.glob(".render-temp-*"))

    # Generate an independent clip with repeatable GOPs and no video edit list.
    other = root / "external"
    other.mkdir()
    colors = [(34, 100, 180), (180, 160, 20), (210, 36, 70), (40, 215, 70)]
    for i in range(20):
        color = colors[i//5]
        png(other / f"frame-{i:06d}.png", 64, 48, color, color)
    base = ("-framerate", "10", "-i", "external/frame-%06d.png", "-an", "-c:v", "libx264", "-threads", "1",
            "-g", "5", "-keyint_min", "5", "-sc_threshold", "0", "-pix_fmt", "yuv420p",
            "-vf", "scale=out_color_matrix=bt709:out_range=tv,setsar=1,setparams=range=limited:color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709", "-color_range", "tv", "-colorspace", "bt709",
            "-color_primaries", "bt709", "-color_trc", "iec61966-2-1", "-movflags", "+faststart+write_colr")
    ff(*base, "-profile:v", "baseline", "-bf", "0", "-use_editlist", "0", "external.mp4")
    packets = probe("external.mp4", "-select_streams", "v:0", "-show_packets")["packets"]
    assert [i for i, p in enumerate(packets) if "K" in p["flags"]] == [0, 5, 10, 15]
    doc = {"schema": 1, "width": 64, "height": 48, "fps": 10,
           "sources": {"clip": {"kind": "mp4", "path": "external.mp4"}},
           "clips": [{"source": "clip", "start": 7, "count": 12}]}
    (root / "project.json").write_text(json.dumps(doc))
    def timeline(action, *args, error=None):
        return cli("timeline", action, "project.json", "--media", "native", *args, error=error)
    layout = json.loads(timeline("inspect", "--format", "json"))
    assert layout["frames"] == 12 and layout["media_backend"] == "native"
    timeline("preview", "--frame", "9", "--output", "still.png") # source 16, second picture of GOP 4
    actual = ff("-i", "still.png", "-pix_fmt", "rgb24", "-threads", "1", "-f", "rawvideo", "pipe:1")
    assert close(actual[:3], colors[3], 7), actual[:3]
    timeline("render", "--output", "composed")
    assert len(list((root / "composed").glob("*.png"))) == 12
    pcm(root / "timeline.wav", 44100, 52920, 35280)
    doc["audio"] = "timeline.wav"
    (root / "project.json").write_text(json.dumps(doc))
    timeline("export", "--output", "cut.mp4")
    assert probe("cut.mp4", "-show_streams")["streams"][1]["sample_rate"] == "44100"
    timeline("export", "--output", "cut.mp4", error="already exists")
    timeline("split", "--clip", "0", "--at", "3", "--output", "split.json")

    ff(*base, "-profile:v", "high", "-bf", "0", "-use_editlist", "0", "high.mp4")
    ff(*base, "-profile:v", "baseline", "-bf", "0", "-use_editlist", "1", "with-edits.mp4")
    raw = (root / "external.mp4").read_bytes()
    (root / "short.mp4").write_bytes(raw[:-10])
    del doc["audio"]
    for bad, error in (("high.mp4", "Constrained Baseline"), ("with-edits.mp4", "edit lists"), ("short.mp4", "truncated or invalid box")):
        doc["sources"]["clip"]["path"] = bad
        (root / "project.json").write_text(json.dumps(doc))
        timeline("export", "--output", "bad.mp4", error=error)
        assert not (root / "bad.mp4").exists()
    print("Native CLI with no media tools on PATH: video, timeline, later-GOP seek, profile rejection and atomic output passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="tramavelo-native-ci-") as work:
        main(Path(work), Path(sys.argv[1]).resolve(strict=True))
