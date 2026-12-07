"""Refresh the native Windows metadata recipe from a verbose Linux release build."""

import argparse
from pathlib import Path
import shlex


def recipe(log: Path) -> dict[tuple[str, str, str], str]:
    units: dict[tuple[str, str, str], str] = {}
    with log.open(encoding="utf-8") as rows:
        for row in rows:
            if "Running \x60" not in row or "--target " not in row or "--crate-name " not in row:
                continue
            args = shlex.split(row.rstrip().split("Running \x60", 1)[1].removesuffix("\x60"))
            if not args[args.index("--target") + 1].endswith("aarch64-skyline-switch.json"):
                continue
            name = args[args.index("--crate-name") + 1]
            source = next(a for a in args if not a.startswith("-") and a.endswith(".rs"))
            suffix = "/".join(source.split("/")[-3:])
            features = ",".join(sorted(a for a in args if a.startswith('feature="')))
            metadata = next(a.split("=", 1)[1] for a in args if a.startswith("metadata="))
            key = (name, suffix, features)
            if key in units and units[key] != metadata:
                raise ValueError(f"ambiguous target crate unit: {key}")
            units[key] = metadata
    if not {"training_rooms", "std", "core", "alloc"}.issubset(k[0] for k in units):
        raise ValueError("use the full verbose log of a fresh Linux release build")
    return units


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    units = recipe(args.log)
    with args.output.open("w", encoding="utf-8", newline="\n") as output:
        for key, metadata in sorted(units.items()):
            print(*key, metadata, sep="\t", file=output)


if __name__ == "__main__":
    main()
