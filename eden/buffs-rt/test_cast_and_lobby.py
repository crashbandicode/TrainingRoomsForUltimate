import sys
import unittest
from unittest.mock import Mock, patch

with patch.dict(sys.modules, routes=Mock()):
    import buffs_rt_steps as rt


class ReceiptTests(unittest.TestCase):
    @staticmethod
    def cast(direct, load=61, fresh=True):
        def event(op, who, frame):
            return f"[TrainingRooms] state buff_{op} entry={who[0]} kind={who[1]} frame={frame}"
        lines = [event("begin", role, 60) for role in direct]
        lines.append(f"[TrainingRooms] state load_request entry=0 frame={load}")
        for role in (rt.HERO, rt.JOKER):
            if fresh:
                lines.append(event("begin", role, load + 1))
            lines.append(event("done", role, load + 2))
        lines.append(f"[TrainingRooms] save_state loaded frame={load + 2}")
        with patch.multiple(rt, _mark=Mock(), _save=Mock(), _read_for=Mock(return_value=lines),
                            _composed=Mock()), patch.object(rt.time, "sleep"):
            rt.mid_cast_load(Mock(), (10,))

    def test_one_frame_after_both_direct_steps_with_fresh_load_steps(self):
        self.cast([rt.HERO, rt.JOKER])
        for direct, frame, fresh in [([rt.HERO], 61, True), ([rt.HERO, rt.JOKER], 68, True),
                                     ([rt.HERO, rt.JOKER], 61, False)]:
            with self.subTest(direct=direct, frame=frame, fresh=fresh), self.assertRaises(RuntimeError):
                self.cast(direct, frame, fresh)

    def test_room_uses_the_partner_entry(self):
        for entry in (4, 0):
            role = [entry, "Joker"]
            lines = [f"[TrainingRooms] state buff_{op} entry={entry} kind=Joker" for op in ("begin", "done")]
            with patch.multiple(rt, _mark=Mock(), _save=Mock(), _gather=Mock(return_value=([role], lines))):
                if entry == 4:
                    rt.lobby_buffed(Mock())
                else:
                    with self.assertRaises(RuntimeError):
                        rt.lobby_buffed(Mock())


if __name__ == "__main__":
    unittest.main()
