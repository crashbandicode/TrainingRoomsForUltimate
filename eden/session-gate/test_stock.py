"""Offline tests of the stock pad route and raw diagnostic classification."""
from contextlib import ExitStack
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import json
import sys
import unittest
import zlib
from unittest.mock import Mock, patch

playbook = Path(sys.argv.pop(1))
sys.path[:0] = [str(Path(__file__).resolve().parent), str(playbook / "tools/eden-runner")]
import attend
import climbers_trace
import steps
import state_gate


def fixture():
    native = {"input.owner": "native", "dialog": "none", "focus.source": "native"}
    smash = {**native, "screen.context": "smash"}
    tile = {**smash, "focus.source": "tile.cursor"}
    return {
        "schema": 1, "calibration": "synthetic fixture for route unit tests only", "synthetic": True,
        "guard": "zr", "walk": 1,
        "plugins": {"libssbu_hw_bridge.nro": "a" * 64, "libssbu_tile_cursor.nro": "b" * 64},
        "steps": [
            {"ui": steps.routes._main_tab("smash"), "press": "a"},
            {"ui": {**native, "screen": "main_menu", "screen.layer": "submenu", "screen.tab": "smash",
                    "focus.id": "test-smash"}, "press": "a"},
            {"ui": {**smash, "screen": "rules", "focus.id": "test-two-stock"}, "press": "a",
             "capture": "stock-rules-hazards-on"},
            {"ui": {**tile, "screen": "stage_select"}, "press": "a", "capture": "stock-smashville",
             "tile": {"screen": "sss", "layout": "test-stage-layout", "settled": "1", "name": "Smashville"}},
            {"ui": {**tile, "screen": "css.smash"}, "press": "plus", "capture": "stock-cpu-ready",
             "tile": {"screen": "css", "layout": "test-css-layout", "settled": "1", "local.token": "placed"}},
        ],
    }


def sample(values):
    return SimpleNamespace(values=values, clock=("test-boot", 1, 1))


def diagnostic(mode="0x00000123", rate="Some(0)"):
    return (
        f"111 #1 [SessionGate] first_fighter mode={mode} melee=0x20 shield_bits=Some(1067000000) "
        f"rate_code={rate} update_rate=Some(60) step_bits=Some(0) hazard=Some(1)"
    )


class StockTests(unittest.TestCase):
    def run_route(self, plan, samples, context):
        io = Mock()
        with ExitStack() as stack:
            stack.enter_context(patch.object(steps.routes, "BridgePickerIO", return_value=io))
            stack.enter_context(patch.object(steps.routes, "_armed_native_sample", side_effect=samples))
            stack.enter_context(patch.object(steps.native_picker, "wait_scene_transition", return_value=samples[0]))
            stack.enter_context(patch.object(steps, "stock_tile", side_effect=lambda _io, step, *_: sample(step["tile"])
                                            if "tile" in step else None))
            stack.enter_context(patch.object(steps, "save"))
            steps.stock_navigation(context, plan, samples[0], Mock())
        io.cursor.close.assert_called_once()

    def test_verified_gates_send_one_real_press_each(self):
        plan = fixture()
        context = Mock()
        self.run_route(plan, [sample(action["ui"]) for action in plan["steps"]], context)
        self.assertEqual([call.args for call in context.press.call_args_list],
                         [(button, 105) for button in ("a", "a", "a", "a", "plus")])

    def test_unknown_or_wireless_gate_does_not_send_pad(self):
        plan = fixture()
        context = Mock()
        samples = [sample({**plan["steps"][0]["ui"], "input.owner": "unknown"})]
        with self.assertRaisesRegex(RuntimeError, "stock Smash"):
            self.run_route(plan, samples, context)
        context.press.assert_not_called()
        plan["steps"][-1]["ui"]["screen.context"] = "local_wireless"
        with self.assertRaisesRegex(RuntimeError, "stock offline Smash"):
            steps.validate_stock_route(plan)

    def test_wrong_rule_mode_or_unqualified_cpu_gate_is_rejected(self):
        plan = fixture()
        plan["steps"][2]["ui"].pop("focus.id")
        with self.assertRaisesRegex(RuntimeError, "ruleset focus"):
            steps.validate_stock_route(plan)
        plan = fixture()
        plan["steps"][-1]["tile"]["local.token"] = "held"
        with self.assertRaisesRegex(RuntimeError, "P1 placed"):
            steps.validate_stock_route(plan)

    def test_attended_stills_are_bound_to_the_observed_screen_and_single_pad_input(self):
        source = fixture()
        for drift in (False, True):
            with self.subTest(drift=drift), TemporaryDirectory() as out:
                folder = Path(out)
                ctx = Mock()
                ctx.row_dir = folder
                ctx.runner.still_records = {}
                actions = source["steps"]
                gates = [dict(action["ui"]) for action in actions]
                records = [sample(gate) for gate in gates]

                def capture(name):
                    nonlocal stamp
                    stamp = folder / f"{name}.png"
                    stamp.write_bytes(name.encode("utf-8"))
                    ctx.runner.still_records[str(stamp)] = {"status": "fresh"}
                    return stamp

                def save(_ctx, name, fields):
                    if name.startswith("stock-observation-"):
                        index = fields["index"] - 1
                        action = actions[index]
                        reply = folder / f"stock-response-{index + 1:02d}.json"
                        attend.send(fields, reply, fields["id"], action["press"], "visible offline menu",
                                    action.get("capture"))

                stamp = None
                ctx.shot.side_effect = capture
                rechecks = [(record, gate) for record, gate in zip(records, gates) for _ in range(2)]
                if drift:
                    rechecks[1] = (records[1], gates[1])
                with ExitStack() as stack:
                    stack.enter_context(patch.object(steps, "attended_observe", side_effect=rechecks))
                    stack.enter_context(patch.object(steps, "attended_tile", return_value=None))
                    stack.enter_context(patch.object(steps, "save", side_effect=save))
                    stack.enter_context(patch.object(steps.routes, "BridgePickerIO", return_value=Mock()))
                    if drift:
                        with self.assertRaisesRegex(RuntimeError, "changed after"):
                            steps.attended_stock(ctx, records[0], Mock())
                        ctx.press.assert_not_called()
                    else:
                        steps.attended_stock(ctx, records[0], Mock())
                        self.assertEqual([call.args for call in ctx.press.call_args_list],
                                         [(action["press"], 105) for action in actions])

    def test_attended_fallback_rejects_online_rules_and_contradictory_native_tiles(self):
        foreign = {**fixture()["steps"][2]["ui"], "screen.context": "local_wireless", "observation.active": "yes"}
        state = SimpleNamespace(values=foreign, clock=("0x0000000000000001", 1, 1),
                                block={"name": "ssbu.ui", "schema": "ssbu.ui/1", "filtered": False})
        self.assertIsNone(steps.offline_gate(state))
        state.values["screen.context"] = "unknown"
        self.assertEqual(steps.offline_gate(state)["screen"], "rules")
        with self.assertRaisesRegex(RuntimeError, "disagrees"):
            steps.attended_input({"screen": "stage_select"}, {"press": "a", "witness": "stock-smashville"},
                                 {"stock-rules-hazards-on"}, sample({"name": "Battlefield"}))
        with self.assertRaisesRegex(RuntimeError, "matching witnesses"):
            steps.attended_input({"screen": "css.smash"}, {"press": "plus", "witness": "stock-cpu-ready"}, set())

    def test_attended_rules_editor_requires_witnesses_and_css_stick_is_local_only(self):
        rules = {"screen": "rules"}
        entered = {"press": "x"}
        self.assertEqual(steps.attended_input(rules, entered, set()), ("x", None))
        with self.assertRaisesRegex(RuntimeError, "outside"):
            steps.attended_input({"screen": "stage_select"}, entered, set())
        submit = {"press": "plus", "witness": "stock-hazards-on"}
        with self.assertRaisesRegex(RuntimeError, "matching witnesses"):
            steps.attended_input(rules, submit, set())
        verified = {"stock-two-stock", "stock-hazards-on"}
        self.assertEqual(steps.attended_input(rules, submit, {"stock-two-stock"}), ("plus", "stock-hazards-on"))
        commit_stage = {"press": "a", "witness": "stock-smashville"}
        with self.assertRaisesRegex(RuntimeError, "disagrees"):
            steps.attended_input({"screen": "stage_select"}, commit_stage, verified,
                                 sample({"name": "Smashville", "form": "battlefield"}))
        css = {"screen": "css.smash"}
        analog = {"press": "css-down-left"}
        self.assertEqual(steps.attended_input(css, analog, verified), ("css-down-left", None))
        with self.assertRaisesRegex(RuntimeError, "outside"):
            steps.attended_input(rules, analog, verified)

    def test_attended_native_rules_confirmation_requires_stable_prefilled_applet(self):
        identity = {"name": "1v1 1", "window": "rules-keyboard"}
        ctx = Mock()
        with patch.object(steps, "rules_keyboard", side_effect=[identity, {**identity, "name": "changed"}]):
            with self.assertRaisesRegex(RuntimeError, "changed"):
                steps.confirm_rules_name(ctx)
        ctx.press.assert_not_called()
        with patch.object(steps, "rules_keyboard", side_effect=[identity, identity, None]), patch.object(steps, "save") as record:
            steps.confirm_rules_name(ctx)
        ctx.press.assert_called_once_with("plus", 105)
        self.assertEqual(record.call_args.args[2]["closed"], True)

    def test_native_rules_applet_checks_active_owned_prefilled_editor(self):
        online = "unowned"
        window = {"class": "QtSoftwareKeyboardDialog", "visible": True, "enabled": True, "modality": True,
                  "window": "test", "id": "test", "properties": {"isActiveWindow": {"value": True}}}
        editor = {"class": "QTextEdit", "visible": True, "window": online, "name": "text_edit_osk",
                  "properties": {"plainText": {"value": "1v1 1"}}}
        ctx = Mock()
        ctx.call.return_value = [window, editor]
        with self.assertRaisesRegex(RuntimeError, "no unique prefilled"):
            steps.rules_keyboard(ctx)
        editor["window"] = "test"
        self.assertEqual(steps.rules_keyboard(ctx), {"name": "1v1 1", "window": "test"})
        window["properties"]["isActiveWindow"]["value"] = False
        with self.assertRaisesRegex(RuntimeError, "qualified active"):
            steps.rules_keyboard(ctx)

    def test_attendee_cannot_approve_changed_or_reused_stills(self):
        from hashlib import sha256
        with TemporaryDirectory() as out:
            still = Path(out) / "still.png"
            still.write_bytes(b"current")
            reply = Path(out) / "reply.json"
            request = {"id": "abc", "still": still.name, "sha256": sha256(b"current").hexdigest()}
            with self.assertRaisesRegex(RuntimeError, "exact observation ID"):
                attend.send(request, reply, "old", "a", "description", None)
            attend.send(request, reply, "abc", "a", "description", None)
            with self.assertRaises(FileExistsError):
                attend.send(request, reply, "abc", "b", "description", None)
            still.write_bytes(b"changed")
            with self.assertRaisesRegex(RuntimeError, "still changed"):
                attend.send(request, reply, "abc", "a", "description", None)

    def test_climbers_leader_jab_keeps_the_pair_roles_distinct(self):
        def snapshot(p1, cpu):
            return {"fighters": [{"status": p1}, {"status": cpu}]}
        self.assertTrue(steps.leader_jab([snapshot(0, 39)]))
        self.assertTrue(steps.leader_jab([snapshot(39, 0)], leader=0))
        self.assertFalse(steps.leader_jab([snapshot(39, 0)]))
        self.assertFalse(steps.leader_jab([snapshot(39, 39)]))

    def test_climbers_mapped_core_preserves_every_internal_byte(self):
        idle = {"buttons": 0, "lstick_x": 0, "lstick_y": 0, "rstick_x": 0, "rstick_y": 0}
        stick = {**idle, "lstick_x": -127}
        jab = {**idle, "buttons": 1}
        core = steps.climbers_mapped_bytes([idle, stick, idle, jab, idle])
        self.assertEqual(core, bytes.fromhex("000000008100000000000000000000000100000000000000"))
        self.assertEqual(core, steps.climbers_mapped_bytes([stick, idle, jab]))
        self.assertNotEqual(core, steps.climbers_mapped_bytes([stick, jab]))
        self.assertNotEqual(core, steps.climbers_mapped_bytes([stick, idle, {**jab, "buttons": 3}]))

    def test_climbers_roster_requires_fresh_nana_presence_or_absence(self):
        native = {"scene": {"class": "training"}, "roster": {0: {"kind": 0, "nana": False},
                                                             1: {"kind": 75, "nana": False}},
                  "roster_frames": {0: 10, 1: 11}}
        def observe(_ctx, select, **_kwargs):
            self.assertTrue(select(native))
            self.assertFalse(select({**native, "roster_frames": {0: 10, 1: 10}}))
            self.assertFalse(select({**native, "roster": {**native["roster"], 1: {"kind": 75, "nana": True}}}))
            return native
        with patch.object(steps.routes, "wait_native", side_effect=observe):
            self.assertEqual(steps.climbers_roster(Mock(), partner=False, newer_than=10), native)

    def test_climbers_trace_compares_delayed_jabs_and_stick_to_human(self):
        def samples(lag, missing_partner_frame=None):
            evidence = []
            actions = (42, 83, 124)
            for frame in range(160):
                def body(delay, actor):
                    buttons = int(any(0 <= frame - delay - start < 5 for start in actions))
                    x = -.7 if 3 <= frame - delay < 15 else 0.
                    return {"id": actor, "buttons": buttons, "left_x": x,
                            "status": 39 if buttons else 0, "x": max(0, min(12, frame - delay - 3))}
                evidence.append({"frame": frame, "leader": body(0, 11),
                                 "partner": body(lag, 12) if frame != missing_partner_frame else None})
            return evidence
        human = climbers_trace.measured_phase(samples(7))
        self.assertEqual(climbers_trace.assert_fixed_phase(human),
                         {"attack_delays": [7, 7, 7], "left_stick_delays": [7]})
        self.assertGreater(human["separation"][0]["largest"], human["separation"][0]["first"])
        self.assertEqual(climbers_trace.assert_fixed_phase(climbers_trace.measured_phase(samples(8)), human)
                         ["left_stick_delays"], [8])
        with self.assertRaisesRegex(RuntimeError, "differs"):
            climbers_trace.assert_fixed_phase(climbers_trace.measured_phase(samples(13)), human)
        with self.assertRaisesRegex(RuntimeError, "three"):
            climbers_trace.assert_fixed_phase(climbers_trace.measured_phase(samples(7, missing_partner_frame=46)), human)
        with self.assertRaisesRegex(RuntimeError, "delayed"):
            climbers_trace.assert_fixed_phase(climbers_trace.measured_phase(samples(0)), human)

    def test_diagnostic_interval_can_cross_one_proven_rotation(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "practice-diagnostics.log"
            path.write_bytes(b"before\nfirst\n")
            origin = (path, path.stat().st_ino, len(b"before\n"))
            self.assertEqual(steps.new_log(origin), ["first"])
            previous = path.with_name("practice-diagnostics.previous.log")
            path.replace(previous)
            path.write_bytes(b"second\n")
            self.assertEqual(steps.new_log(origin), ["first", "second"])
            path.replace(previous)
            path.write_bytes(b"third\n")
            with self.assertRaisesRegex(RuntimeError, "complete observed interval"):
                steps.new_log(origin)

    def test_climbers_probe_keeps_positive_absence_distinct_from_unavailable(self):
        leader = "00000010,00000001,-1,0,39,0,4.5,10.25"
        raw = [f"timestamp [TrainingRooms] partner_probe frame={frame} owner=15 entry=1 phase=cpu-idle "
               f"leader={leader} partner={partner}"
               for frame, partner in enumerate(("00000020,00000000,0,0,0,0,1.75,10.25", "unavailable", "absent"), 1)]
        samples = climbers_trace.parse_phase(raw, "cpu-idle", 1)
        self.assertEqual(samples[0]["leader"]["left_x"], -1)
        self.assertEqual(samples[0]["partner"]["id"], 32)
        self.assertEqual(climbers_trace.measured_phase(samples)["absence_after_pair"], [3])
        with self.assertRaisesRegex(RuntimeError, "owned"):
            climbers_trace.parse_phase([*raw, raw[-1].replace("owner=15", "owner=16")], "cpu-idle", 1)
        with self.assertRaisesRegex(RuntimeError, "owned"):
            climbers_trace.parse_phase(raw, "cpu-idle", 0)

    def test_aerial_drift_requires_a_winning_write_and_delayed_partner_edge(self):
        def pair(frame, leader, nana, status=54):
            return (f"[TrainingRooms] partner_probe frame={frame} owner=17 entry=1 phase=cpu-idle "
                    f"leader=00000011,00000000,{leader},0,{status},1,4.5,6 "
                    f"partner=00000022,00000000,{nana},0,0,1,2,6")
        merged = [pair(9, 0, 0, 0), pair(10, -1, 0), pair(17, -1, -1)]
        write = ("[TrainingRooms] partner_probe_reaction frame=10 owner=17 entry=1 id=00000011 "
                 "stock=00000000,0,0 applied=00000000,-1,0")
        self.assertEqual(climbers_trace.assert_aerial_drift([pair(12, 0, 0)], merged + [write], -1)
                         ["paired_stick_edge"]["lag"], 7)
        with self.assertRaisesRegex(RuntimeError, "winning write|receipt-owned"):
            climbers_trace.assert_aerial_drift([pair(12, 0, 0)], merged, -1)
        with self.assertRaisesRegex(RuntimeError, "unexpectedly"):
            climbers_trace.assert_aerial_drift([pair(12, 0, 0), write], merged + [write], -1)

    def test_first_marker_has_exact_tuple_and_preserves_none(self):
        scene = {"mode": 0x123, "melee": 0x20}
        actual = steps.first_values([diagnostic("0x00121212"), diagnostic(rate="None")], scene)
        self.assertEqual(actual["values"]["shield_bits"], 1067000000)
        self.assertIsNone(actual["values"]["rate_code"])
        with self.assertRaisesRegex(RuntimeError, "Expected one"):
            steps.first_values([diagnostic(), diagnostic()], scene)

    def test_same_practice_hazards_loan_needs_pre_stock_release(self):
        borrow = "[SessionGate] stage_hazards event=borrow original=1 applied=0"
        release = "[SessionGate] stage_hazards event=release original=1 applied=0 current=0"
        self.assertEqual(steps.hazard_loan([borrow, borrow, release]), [borrow, borrow, release])
        with self.assertRaisesRegex(RuntimeError, "followed by release"):
            steps.hazard_loan([borrow, release, borrow, release])
        with self.assertRaisesRegex(RuntimeError, "followed by release"):
            steps.hazard_loan([borrow])

    def test_slow_slot_requires_native_held_and_original_words(self):
        good = "[SessionGate] slow_slot event=release table=0x80000400 slot=1 held=258 original=0"
        self.assertEqual(steps.slow_slot_release([good])[0]["original"], 0)
        with self.assertRaisesRegex(RuntimeError, "No distinct"):
            steps.slow_slot_release([good.replace("held=258", "held=0")])

    def test_last_bounded_walk_pulse_can_return_a_stock_loss(self):
        def state(frame, stock, dead):
            scene = {"mode": 0x123, "melee": 0x10, "class": "local_vs", "battle": True,
                     "netplay": False, "frame": frame}
            return {"scene": scene, "fighters": {0: {"dead": dead, "stock": stock}}}

        context = Mock()
        death = state(11, 1, 1)
        spawn = state(12, 1, 0)
        frames = [state(n, 2, 0) for n in range(2, 11)] + [death, spawn]
        with patch.object(steps, "vs_frame", side_effect=frames):
            self.assertEqual(steps.stock_ko(context, state(1, 2, 0), 1, Mock()), (death, spawn))
        self.assertEqual(context.stick.call_count, 10)

    def test_local_vs_requires_native_battle_offline_initialized(self):
        scene = {"class": "local_vs", "netplay": False, "battle": True, "init": True, "ldn": "none", "frame": 1}
        self.assertTrue(steps.live_vs({"scene": scene}))
        self.assertFalse(steps.live_vs({"scene": {**scene, "netplay": True}}))
        self.assertFalse(steps.live_vs({"scene": {**scene, "init": False}}))
        self.assertFalse(steps.live_vs({"scene": {**scene, "ldn": "waiting"}}))





PRACTICE_BOOT = "0x00000000000005f3"
MENU_CAPTURE = {
    "scene": "training", "open": "0", "recording.capture.role": "cpu", "playback.indicator": "",
}
PRACTICE_IDLE = {"game": "none", "phase": "idle", "cpu.1.ai_thinks": "120"}


class FencedPracticeIO:
    """Recorded bridge framing, including the provider-body CRC and no picker fields."""
    def __init__(self, path):
        self.path = path
        path.touch()
        self.cursor = steps.routes.LogCursor(path, hold=False)
        self.connection = 0
        self.queued = None

    def queue(self, values, *, revision, boot=PRACTICE_BOOT, reconnect=False):
        self.queued = (values, revision, boot, reconnect)

    def read(self, provider, cap):
        values, rev, boot, reconnect = self.queued
        payload = [f"schema={provider}/1", *(f"{key}={value}" for key, value in values.items())]
        stamp = " frame=83 wall=4593"
        crc = zlib.crc32("\n".join(payload).encode())
        rows = [f"[Bridge] state begin name={provider} schema={provider}/1 rev={rev} boot={boot} "
                f"lines={len(payload)} filtered=0{stamp}",
                *(f"[Bridge] state.{i} {item}{stamp}" for i, item in enumerate(payload)),
                f"[Bridge] state end name={provider} rev={rev} crc={crc:08x}{stamp}"]
        if reconnect:
            rows.insert(0, "[Adapter] reconnect")
            self.connection += 1
        with self.path.open("a", encoding="utf-8") as log:
            log.write("\n".join(rows) + "\n")
        parsed = state_gate.latest("\n".join(self.cursor.read()), provider)
        return steps.native_picker.Sample(parsed, self.connection)


class PracticeObservationTests(unittest.TestCase):
    def setUp(self):
        self.temp = TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "bridge.log"

    def reply(self, provider, values, *, revision=11, prior=None, boot=PRACTICE_BOOT, reconnect=False):
        io = FencedPracticeIO(self.path)
        io.queue(values, revision=revision, boot=boot, reconnect=reconnect)
        return steps.practice_observation.observe(io, provider, 1, prior)

    def test_menu_capture_and_idle_have_no_picker_observation_field(self):
        active = self.reply("tr.menu", MENU_CAPTURE)
        idle = self.reply("tr.menu", MENU_CAPTURE | {"recording.capture.role": ""}, revision=12, prior=active)
        self.assertEqual(active.clock[:2], (PRACTICE_BOOT, 11))
        self.assertGreater(idle.clock[1:], active.clock[1:])
        self.assertEqual(idle.values["recording.capture.role"], "")

    def test_same_practice_payload_and_revision_are_read_fresh(self):
        first = self.reply("tr.practice", PRACTICE_IDLE)
        later = self.reply("tr.practice", PRACTICE_IDLE, prior=first)
        self.assertEqual(later.clock[:2], first.clock[:2])
        self.assertGreater(later.clock[2], first.clock[2])

    def test_changed_payload_cannot_reuse_the_revision(self):
        prior = self.reply("tr.practice", PRACTICE_IDLE)
        with self.assertRaisesRegex(RuntimeError, "contradictory practice reply"):
            self.reply("tr.practice", PRACTICE_IDLE | {"cpu.1.ai_thinks": "121"}, prior=prior)

    def test_reconnect_between_independently_fenced_replies_is_refused(self):
        prior = self.reply("tr.menu", MENU_CAPTURE)
        with self.path.open("a", encoding="utf-8") as out:
            out.write("[Adapter] reconnect\n")
        with self.assertRaisesRegex(RuntimeError, "reconnected"):
            self.reply("tr.menu", MENU_CAPTURE, revision=12, prior=prior)

    def test_boot_and_log_epoch_changes_are_refused(self):
        prior = self.reply("tr.practice", PRACTICE_IDLE)
        with self.assertRaisesRegex(RuntimeError, "boot, log epoch or reply order changed"):
            self.reply("tr.practice", PRACTICE_IDLE, prior=prior, boot="0x00000000000005f4")
        self.path.rename(self.path.with_suffix(".old"))
        with self.assertRaisesRegex(RuntimeError, "boot, log epoch or reply order changed"):
            self.reply("tr.practice", PRACTICE_IDLE, prior=prior)

    def test_reconnect_during_direct_read_is_refused(self):
        with self.assertRaisesRegex(RuntimeError, "connection changed during its fenced read"):
            self.reply("tr.menu", MENU_CAPTURE, reconnect=True)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--write-fixture":
        Path(sys.argv[2]).write_text(json.dumps(fixture(), indent=2) + "\n", encoding="utf-8")
    else:
        unittest.main()
