#!/usr/bin/env python3
"""Create a synthetic mixed project using the scene and timeline preset catalog."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("bin", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    cli = str(a.bin.resolve(strict=True))
    out = a.output
    subprocess.run([sys.executable, str(HERE.parent / "draft" / "make.py"), cli, str(out)], check=True)
    shutil.copyfile(HERE / "motion.json", out / "presets.json")
    subprocess.run([cli, "motion", str(out / "presets.json"), "--threads", "1", "--output", str(out / "named")], check=True)
    doc = json.loads((out / "portrait-3d.json").read_text(encoding="utf-8"))
    doc["sources"]["middle"]["path"] = "named"
    doc["clips"][1]["transition"] = {"schema": 1, "name": "slide", "frames": 5, "direction": "up", "easing": "smooth"}
    doc["clips"][2]["motion"] = {"schema": 1, "name": "object_punch_in", "offset": 5, "frames": 5, "scale": 1.2}
    doc["clips"][2]["transition"] = {"schema": 1, "name": "dissolve", "frames": 5, "easing": "linear"}
    (out / "named-timeline.json").write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
