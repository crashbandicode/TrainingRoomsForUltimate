"""Reject build-machine paths in shipped or diagnostic Switch NROs.

Run after collection: python3 -I tools/nro_path_check.py <nro> [<nro> ...]
Rust panic locations may be packed without NUL separators. Recognize common
host roots anywhere and other rooted source paths at a path boundary. Cargo's
virtual /rustc/<revision> and /cargo/build-dir names identify source, not a host.
"""
import argparse
from pathlib import Path
import re
import struct
import sys


HOST_ROOT = re.compile(
    rb"/(?:home|Users|root|private/var)/|\\Users\\",
    re.IGNORECASE,
)
SOURCE_PATH = re.compile(
    rb"(?:(?<![a-zA-Z0-9_./:\\-])|(?<=\.rs))"
    rb"(?P<root>[a-zA-Z]:[/\\]|\\\\|/(?!rustc/[a-f0-9]{40}[/\\]|cargo/build-dir[/\\]))"
    rb"[^\x00-\x1f\x7f<>\"|]*?\.rs\b"
)

RUST_SOURCE = re.compile(rb"[/\\][a-zA-Z0-9_.-]+\.rs")


def check(path):
    data = path.read_bytes()
    if data[0x10:0x14] != b"NRO0":
        return "expected an NRO0 file"
    if len(data) < 0x80:
        return "incomplete NRO header"
    offset, size = struct.unpack_from("<II", data, 0x28)
    if offset < 0x80 or size == 0 or offset + size > len(data):
        return "missing or incomplete NRO read-only segment"
    match = HOST_ROOT.search(data) or SOURCE_PATH.search(data)
    if match:
        prefix = match.groupdict().get("root", match.group())
        return f"build-machine path at 0x{match.start():x} ({prefix.decode('ascii')})"
    if not RUST_SOURCE.search(data, offset, offset + size):
        return "no Rust source location found in the read-only segment"
    return None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("nro", type=Path, nargs="+")
    failures = 0
    for path in parser.parse_args(argv).nro:
        try:
            error = check(path)
        except OSError as exc:
            error = str(exc)
        if error:
            print(f"FAIL {path.name}: {error}", file=sys.stderr)
            failures += 1
        else:
            print(f"PASS {path.name}: no build-machine path")
    return int(failures != 0)


if __name__ == "__main__":
    sys.exit(main())
