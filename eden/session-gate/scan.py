"""Scan the owned Eden console with the TrainingRooms playbook adapter."""
import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "harness"))
from gv import verdict


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("console", type=Path)
    parser.add_argument("--window", nargs=2, required=True, type=float, metavar=("START", "END"))
    args = parser.parse_args()
    if not 0 <= args.window[0] < args.window[1]:
        parser.error("window must be increasing, using the console log's elapsed seconds")
    lines = args.console.read_text(encoding="utf-8", errors="replace").splitlines()
    result = verdict(lines, args.window)
    print(json.dumps({"lines": len(lines), "window": args.window, **result}, indent=2))
    return int(bool(result["fail"] or result["review"]))


if __name__ == "__main__":
    sys.exit(main())