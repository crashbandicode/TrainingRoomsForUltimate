"""Exercise the BTT row's timing proof without driving Eden."""
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
from zlib import crc32

sys.path.insert(0, os.environ.get(
    "EDEN_RUNNER", str(Path.home() / "ssbu-mod-playbook/tools/eden-runner")
))
with patch.dict(sys.modules, {"routes": Mock()}):
    import buffs_rt_steps as steps


def state_lines(frame, rev, values):
    payload = [f"{key}={value}" for key, value in values.items()]
    crc = crc32("\n".join(payload).encode())
    lines = [
        f"[Bridge] state begin name=tr.practice schema=tr.practice/1 "
        f"rev={rev} boot=test lines={len(payload)} filtered=0",
        *(f"[Bridge] state.{n} {row}" for n, row in enumerate(payload)),
        f"[Bridge] state end name=tr.practice rev={rev} crc={crc:08x}",
    ]
    return [f"{line} frame={frame} wall=0.0" for line in lines]


class BttReadyTest(unittest.TestCase):
    def run_row(self, *, show_cpu=False, age=6):
        if show_cpu:
            begin, ready, dones, live = 6290, 6308, [(1, "Joker", 6292), (0, "Hero", 6309)], 6316
        else:
            begin, ready, dones, live = 8816, 8829, [(0, "Hero", 8835)], 8842
        lines = []
        clock = SimpleNamespace(now=0.0, monotonic=lambda: clock.now, sleep=Mock())
        cursor = Mock()

        def read():
            result = lines.copy()
            lines.clear()
            return result

        cursor.read.side_effect = read

        def macro_play(method, _params):
            if method != "macro.play":
                return
            for entry, kind, _frame in dones:
                lines.append(f"[TrainingRooms] state buff_begin entry={entry} kind={kind} frame={begin} wall=0.0")
            for entry, kind, frame in dones:
                if frame < ready:
                    lines.append(f"[TrainingRooms] state buff_done entry={entry} kind={kind} frame={frame} wall=0.0")

        snapshots = [(ready, "ready", 0), (live, "live", age)]
        snapshots.extend((live + n, "live", None if age is None else age + n) for n in range(1, 8))
        polls = iter(snapshots)

        def read_state(*_args):
            values = {"schema": "tr.practice/1", "game": "btt"}
            if not ctx.call.called:
                values.update({"phase": "placing", "target.count": "1"})
                return {"values": values, "rev": 1}, "any"
            frame, phase, frames = next(polls)
            clock.now += 0.4 if phase == "ready" else 0.01 if frame == live else 1.0
            values["phase"] = phase
            if frames is not None:
                values["attempt.frames"] = str(frames)
            lines.extend(state_lines(frame, frame, values))
            if phase == "ready":
                for entry, kind, done in dones:
                    if done >= ready:
                        lines.append(f"[TrainingRooms] state buff_done entry={entry} kind={kind} frame={done} wall=0.0")
            return {"values": values, "rev": frame}, "any"

        ctx = Mock()
        ctx.call.side_effect = macro_play
        ctx.runner._state_block.side_effect = read_state
        with patch.multiple(steps, _start=Mock(), _stop=Mock(), _macro=Mock(return_value="btt.macro"),
                            _mark=Mock(return_value=cursor), _save=Mock(), time=clock):
            return steps.btt_ready(ctx, show_cpu=show_cpu)

    def test_missing_live_age_fails(self):
        with self.assertRaisesRegex(RuntimeError, r"attempt\.frames"):
            self.run_row(age=None)

    def test_live_clock_origin_before_done_fails(self):
        with self.assertRaisesRegex(RuntimeError, "before"):
            self.run_row(age=9)

    def test_captured_ready_and_live_frames_pass(self):
        self.assertEqual(self.run_row()["buff_done"], [steps.HERO])
        self.assertCountEqual(self.run_row(show_cpu=True, age=1)["buff_done"], [steps.HERO, steps.JOKER])


if __name__ == "__main__":
    unittest.main()
