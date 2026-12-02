"""Replay guest-frame evidence for the Break the Targets timing proof."""
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch
from zlib import crc32

sys.path.insert(0, os.environ.get(
    "EDEN_RUNNER", str(Path.home() / "ssbu-mod-playbook/tools/eden-runner")
))
with patch.dict(sys.modules, {"routes": Mock()}):
    import buffs_rt_steps as steps


def state_lines(frame, phase, age):
    payload = ["schema=tr.practice/1", "game=btt", f"phase={phase}"]
    if age is not None:
        payload.append(f"attempt.frames={age}")
    crc = crc32("\n".join(payload).encode())
    suffix = f"frame={frame} wall=0"
    return [
        f"[Bridge] state begin name=tr.practice schema=tr.practice/1 rev={frame} boot=test "
        f"lines={len(payload)} filtered=0 {suffix}",
        *(f"[Bridge] state.{n} {row} {suffix}" for n, row in enumerate(payload)),
        f"[Bridge] state end name=tr.practice rev={frame} crc={crc:08x} {suffix}",
    ]


def cast_lines(entry, kind, begin, done):
    return [
        f"[TrainingRooms] state buff_{event} entry={entry} kind={kind} frame={frame}"
        for event, frame in (("begin", begin), ("done", done))
    ]


class BttReadyTest(unittest.TestCase):
    def hidden_cpu(self, age=6, ready=8829):
        lines = cast_lines(0, "Hero", 8816, 8835) + state_lines(ready, "ready", 0) + state_lines(8842, "live", age)
        return steps._btt_timing(sorted(lines, key=steps._event_frame), [steps.HERO])

    def test_missing_live_age_fails(self):
        with self.assertRaisesRegex(RuntimeError, r"attempt\.frames"):
            self.hidden_cpu(age=None)

    def test_live_clock_origin_before_done_fails(self):
        with self.assertRaisesRegex(RuntimeError, "before"):
            self.hidden_cpu(age=9)

    def test_ready_after_cast_does_not_count(self):
        with self.assertRaisesRegex(RuntimeError, "during a cast"):
            self.hidden_cpu(ready=8836)

    def test_captured_ready_and_live_frames_pass(self):
        self.assertEqual(self.hidden_cpu()["first_counted_frame"], 8837)
        lines = (cast_lines(1, "Joker", 6290, 6292) + cast_lines(0, "Hero", 6290, 6309) +
                 state_lines(6308, "ready", 0) + state_lines(6316, "live", 1))
        shown = steps._btt_timing(sorted(lines, key=steps._event_frame), [steps.HERO, steps.JOKER])
        self.assertEqual(shown["first_counted_frame"], 6316)


if __name__ == "__main__":
    unittest.main()
