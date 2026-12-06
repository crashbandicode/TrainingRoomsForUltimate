"""Read fenced TrainingRooms provider replies without the picker-specific fields."""
from dataclasses import dataclass
from pathlib import Path
import os
import re

import native_picker_io
import state_gate


PROVIDERS = frozenset(("tr.menu", "tr.practice"))
MAX_INTERVAL = 4 * 1024 * 1024


@dataclass(frozen=True)
class Observation:
    block: dict
    log: Path
    identity: tuple[int, int]
    offset: int
    anchor: bytes

    @property
    def values(self):
        return self.block["values"]

    @property
    def clock(self):
        # The final coordinate orders verified bridge replies within this log generation.
        return self.block["boot"], self.block["rev"], self.offset


def observe(io, provider, cap, after=None):
    connection = io.connection
    sample = io.read(provider, cap)
    block = sample.block
    cursor = io.cursor
    if (provider not in PROVIDERS or block.get("name") != provider or block.get("schema") != provider + "/1"
            or block.get("filtered") is not False or type(block.get("rev")) is not int or block["rev"] < 1
            or not re.fullmatch(r"0x[0-9a-f]{16}", block.get("boot", ""))
            or sample.values.get("schema") != block["schema"] or cursor.identity is None):
        raise RuntimeError(f"{provider}: incomplete or wrong-schema practice reply")
    if sample.connection != connection:
        raise RuntimeError(f"{provider}: bridge connection changed during its fenced read")
    pending = len(cursor.pending)
    anchor_end = len(cursor.anchor) - pending
    if anchor_end <= 0:
        raise RuntimeError(f"{provider}: missing complete bridge reply boundary")
    reply = Observation(block, cursor.path, cursor.identity, cursor.offset - pending,
                        cursor.anchor[max(0, anchor_end - cursor.CHECK):anchor_end])
    if after is not None:
        confirm_order(after, reply)
    return reply


def confirm_order(before, after):
    provider = after.block["name"]
    if (before.block["name"] != provider or before.block["schema"] != after.block["schema"]
            or before.block["boot"] != after.block["boot"] or before.log != after.log
            or before.identity != after.identity
            or not 0 < after.offset - before.offset <= MAX_INTERVAL):
        raise RuntimeError(f"{provider}: bridge boot, log epoch or reply order changed")
    with after.log.open("rb") as log:
        stat = os.fstat(log.fileno())
        if (stat.st_dev, stat.st_ino) != after.identity or stat.st_size < after.offset:
            raise RuntimeError(f"{provider}: bridge log epoch changed after its reply")
        log.seek(before.offset - len(before.anchor))
        if log.read(len(before.anchor)) != before.anchor:
            raise RuntimeError(f"{provider}: earlier fenced bridge reply was replaced")
        between = log.read(after.offset - before.offset).decode("utf-8", errors="replace")
    if any(state_gate.BOUNDARY.search(line) or native_picker_io.REPLAY.search(line)
           for line in between.splitlines()):
        raise RuntimeError(f"{provider}: bridge reconnected or lost replay continuity")
    rev = before.block["rev"]
    if after.block["rev"] < rev or (after.block["rev"] == rev and before.values != after.values):
        raise RuntimeError(f"{provider}: stale or contradictory practice reply")

