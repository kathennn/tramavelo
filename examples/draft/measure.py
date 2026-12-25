#!/usr/bin/env python3
"""Measure first complete PNG and process completion on matched timeline inputs."""
import argparse
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile
import time


def measure(argv, first_file, env, log):
    with log.open("wb+") as stream:
        start = time.perf_counter()
        process = subprocess.Popen(argv, stdout=stream, stderr=stream, env=env)
        first = None
        while True:
            if first is None and first_file.is_file():
                first = 1000 * (time.perf_counter() - start)
            ret = process.poll()
            if ret is not None:
                break
            time.sleep(0.001)
        finish = 1000 * (time.perf_counter() - start)
        if ret != 0 or first is None:
            stream.seek(0)
            raise RuntimeError(stream.read().decode(errors="replace"))
    return [round(first, 3), round(finish, 3)]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("bin", type=Path)
    p.add_argument("--media", choices=["native", "ffmpeg"], default="native")
    p.add_argument("--runs", type=int, default=7)
    a = p.parse_args()
    if not 2 <= a.runs <= 20:
        p.error("--runs must be in 2..=20")
    cli = str(a.bin.resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix="tramavelo-draft-measure-") as scratch:
        root = Path(scratch)
        project = root / "project"
        empty_path = root / "empty-path"
        empty_path.mkdir()
        env = os.environ.copy()
        if a.media == "native":
            env["PATH"] = str(empty_path)
        subprocess.run([sys.executable, str(Path(__file__).with_name("make.py")), cli, str(project)],
                       check=True, stdout=sys.stderr)
        report = {"platform": platform.platform(), "logical_cpus": os.cpu_count(),
                  "runs_per_mode": a.runs, "unit": "ms",
                  "column_order": ["first_complete_png", "process_exit"], "media": a.media, "projects": {}}
        for kind in ("2d", "3d"):
            rows = {"final": [], "draft": [], "guided_review": []}
            data = str(project / f"portrait-{kind}.json")
            for i in range(a.runs + 1):
                order = list(rows)
                for mode in order[i % len(order):] + order[:i % len(order)]:
                    out = root / f"{kind}-{i}-{mode}"
                    draft = mode != "final"
                    cmd = [cli, "timeline", "draft" if draft else "render", data,
                           "--media", a.media, "--output", str(out)]
                    if draft:
                        cmd.extend(("--size", "90x160", "--fps", "6"))
                        if mode == "guided_review":
                            cmd.extend(("--safe-area", "10,12,10,15", "--checkpoints", str(project / "review.json")))
                    png = out / ("draft-frames/draft-000000.png" if draft else "frame-000000.png")
                    result = measure(cmd, png, env, root / "process.log")
                    if i:
                        rows[mode].append(result)
            report["projects"][kind] = {mode: {"samples": vals,
                                                    "median": [statistics.median(col) for col in zip(*vals)]}
                                            for mode, vals in rows.items()}
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
