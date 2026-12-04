#!/usr/bin/env python3
"""Summarize hardware evidence v1 records from named TrainingRooms logs."""

import argparse
from pathlib import Path
import re
import sys


LEDGER_ROWS = {
    "btt.path_preview": "Moving-target course preview (v0.5.0)",
    "btt.path_break": "Moving red target scoring (v0.5.0)",
    "form.palette": "#113",
    "ic.refresh": "Solo with a Nana-led costume (v0.4.1)",
}

MAX_RECORD_BYTES = 128
MAX_UPTIME = (1 << 64) - 1
HEADER = re.compile(
    r"([0-9]+) hw=1 path=([a-z0-9_]+(?:\.[a-z0-9_]+)*)"
    r" build=([0-9a-f]{8,40}(?:-dirty)?|unknown)(?: (.+))?\n"
)
VARIANTS = {
    "btt.path_preview": re.compile(r""),
    "btt.path_break": re.compile(r"rule=(?:any|selected)"),
    "form.palette": re.compile(r"role=(?:p1|cpu) kind=[0-9a-f]{2} costume=0[0-7] from=0[0-7]"),
    "ic.refresh": re.compile(r"role=(?:p1|cpu) costume=0[4-7] target=(?:solo|pair)"),
}
UNMAPPED_FIELD = re.compile(r"[a-z_]+=[A-Za-z0-9._-]+")


def valid_variant(path_id: str, variant: str) -> bool:
    schema = VARIANTS.get(path_id)
    if schema is not None:
        return schema.fullmatch(variant) is not None
    if not variant:
        return True
    tokens = variant.split(" ")
    keys = {token.partition("=")[0] for token in tokens}
    return len(keys) == len(tokens) and all(UNMAPPED_FIELD.fullmatch(token) for token in tokens)


def parse_record(line: str) -> tuple[int, str, str, str] | None:
    if len(line) > MAX_RECORD_BYTES or not line.isascii():
        return None
    match = HEADER.fullmatch(line)
    if match is None:
        return None
    time, path_id, build, variant = match.groups()
    uptime = int(time)
    variant = variant or ""
    if uptime > MAX_UPTIME or not valid_variant(path_id, variant):
        return None
    return uptime, build, path_id, variant


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Summarize TrainingRooms hw=1 records in a Markdown table.",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "Logs are read in argument order. Pass events.previous.log first after rotation.\n"
            "Ordinary lines are ignored. Malformed lines are reported by file and line number.\n"
            "Each build, path and variant row counts complete records and shows the first\n"
            "writer uptime in milliseconds in file order. Well-formed unlisted paths are unmapped.\n"
            "The summary lists files read, records, groups, malformed, unmapped and builds seen.\n"
            "Exit 1 if any file cannot be read or any evidence line is malformed. Otherwise exit 0.\n\n"
            "form.palette means a relative form request resolved to a costume in native Training.\n"
            "A row shows that the path ran to that point on that build without a crash.\n"
            "It gives no evidence about picture or sound. Eden logs parse the same way.\n"
            "Console origin is established by how the file was collected."
        ),
    )
    parser.add_argument("logs", nargs="+", type=Path, metavar="LOG")
    logs = parser.parse_args().logs
    groups = {}
    files_read = malformed = 0
    for path in logs:
        try:
            # Keep CR and invalid bytes visible to record validation.
            with path.open(encoding="utf-8", errors="surrogateescape", newline="\n") as log:
                for number, line in enumerate(log, 1):
                    if "hw=1" not in line.split():
                        continue
                    record = parse_record(line)
                    if record is None:
                        print(f"{path}:{number}: malformed hardware evidence", file=sys.stderr)
                        malformed += 1
                        continue
                    uptime, build, path_id, variant = record
                    key = (build, path_id, variant)
                    count, first_seen = groups.get(key, (0, uptime))
                    groups[key] = count + 1, first_seen
        except OSError as error:
            print(f"{path}: {error.strerror or error}", file=sys.stderr)
        else:
            files_read += 1

    print("| path id | variant | feature ledger row | build | count | first seen |")
    print("| --- | --- | --- | --- | --- | --- |")
    records = unmapped = 0
    for (build, path_id, variant), (count, first_seen) in groups.items():
        ledger = LEDGER_ROWS.get(path_id)
        if ledger is None:
            unmapped += count
            ledger = "unmapped"
        print(f"| {path_id} | {variant} | {ledger} | {build} | {count} | {first_seen} |")
        records += count
    print()
    print(f"Files read {files_read}, records {records}, groups {len(groups)}, malformed {malformed}, unmapped {unmapped}.")
    builds = dict.fromkeys(build for build, _, _ in groups)
    print("Builds seen: " + (", ".join(builds) or "none"))
    return int(files_read != len(logs) or malformed != 0)


if __name__ == "__main__":
    sys.exit(main())
