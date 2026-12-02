"""Build buffs-refactor/buffs-rt/eden/packet: the flown strip-fix proof packet's boot, bridge and Training route rows
(as rel-v020's and rb-tr's smoke packets reuse them) with P1 Hero and CPU Joker, a settings fixture with Hero's four
spells and Arsene ticked and Lobby Practice on, and the buffs-rt rows (buffs_rt_steps.py).

usage: make_packet.py <commit> <NRO> [comma-separated rows]; select rt-probe-* explicitly with the probe NRO
"""
import copy
import hashlib
import json
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCE = Path("/home/intpa/smash-training-lobby/artifacts/phase23/docs-campaign-1201/strip-fix/proof/packet")
TREE = "/home/intpa/buffs/buffs-rt/wt"
commit, nro = sys.argv[1], Path(sys.argv[2])
if len(commit) != 40:
    raise SystemExit("give the full commit")
NRO_SHA = hashlib.sha256(nro.read_bytes()).hexdigest()

packet = HERE / "packet"
if packet.exists():
    shutil.rmtree(packet)
shutil.copytree(SOURCE, packet, ignore=shutil.ignore_patterns("__pycache__", "rows.json"))
shutil.copy2(HERE / "buffs_rt_steps.py", packet / "buffs_rt_steps.py")
if (HERE / "buffs_rt_probe.py").exists():  # the (c) cached-body probe (diag NRO from p23/buffs-rt-probe)
    shutil.copy2(HERE / "buffs_rt_probe.py", packet / "buffs_rt_probe.py")

src = json.loads((SOURCE / "rows.json").read_text())
# The go base pins its own shared settings file, so the buffs are set through the bridge in Training (run 1 of
# brt-76d22682-xps-1 showed buff_state all zero with an edited packet fixture).
# Hero's four spells, Arsene; Lobby on; Mash out's attacker Joker (index 70 of the 123-label row: fighter_choices order).
# Cloud's Limit (bit 6) too, for the cached-body probe.
VALUES = {"buff_state": [1, 1, 1, 1, 1, 0, 1] + [0] * 11, "lobby_practice": [1, 0],
          "mashout_attacker": [1 if i == 70 else 0 for i in range(123)]}

rows = {row["id"]: row for row in src["rows"]}
plan = {key: copy.deepcopy(src[key]) for key in ("optional_reads", "start", "recover", "game_id", "gates", "segments",
                                                   "early_stop", "setup")}
plan["setup"][1]["state"] = "Hero (P1) and Joker (CPU) on Final Destination in native Training"
plan["setup"].append({"state": "Hero's four spells and Arsene ticked, Lobby Practice on", "via": "hook",
                      "ref": "routes:tr_settings",
                      "reason": "buff_state and lobby_practice set through the bridge in Training, read back"})
plan["note"] = ("buffs-rt: a drill start applies the selected buffs once, before the drill acts (Training L+R+A, Tech, "
                "Eggs-ercise with Save States Off, Break the Targets, Guard the Edge, a real load during a cast, Mash "
                "out), then a waiting-room smoke. One boot, one Eden, no film.")
plan["target"] = {"plugin": {"tree": TREE, "commit": commit, "nro_sha256": NRO_SHA},
                  "settings": src["target"]["settings"]}
boot, bridge, training = (copy.deepcopy(rows[name]) for name in ("boot", "bridge", "training-route"))
training["steps"][0]["args"] = {"p1": "Hero", "cpu": "Joker", "stage": "Final Destination"}
training["steps"][0]["reason"] = "Training with Hero, Joker and Final Destination."
reads = list(rows["M-fullscreen"]["reads"])
# The base recovery stops only Guard the Edge; idle stops whichever practice game runs (rt-btt left BTT running).
recover = [{"run": "buffs_rt_steps.py:idle", "check": True,
            "reason": "Stop a running practice game through its Start row and reach idle Training."},
           {"gate": "training"}]


def row(id, run, reason, budget, args=None, start="training", gate="training"):
    step = {"run": run if ".py:" in run else f"buffs_rt_steps.py:{run}", "check": True, "effect": True, "reason": reason}
    if args:
        step["args"] = args
    return {"id": id, "start": start, "end": start, "role": "test", "outcome": "pass-fail", "on_failure": "continue",
            "on": "offline", "start_gate": gate, "recover": copy.deepcopy(recover) if start == "training" else [],
            "reads": reads, "steps": [step], "budget_min": budget}


HERO = [0, "Hero"]
fixture_row = {"id": "buffs-fixture", "start": "training", "end": "training", "role": "setup", "on_failure": "stop",
               "on": "offline", "reads": reads, "budget_min": 2,
               "steps": [{"run": "buffs_rt_steps.py:idle", "check": True,
                          "reason": "Idle Training: stop a running practice game through its Start row, close the menu."},
                         {"run": "routes:tr_settings", "args": {"values": VALUES}, "check": True,
                          "reason": "Hero's four spells and Arsene ticked, Lobby Practice on; written and read back."},
                         {"run": "routes:tr_idle", "check": True, "reason": "Back to idle Training."}]}
tests = [
    fixture_row,
    row("rt-lra", "lra", "Training L+R+A with no game: Hero's and Joker's buffs once each.", 2),
    row("rt-tech", "game", "Tech practice Start: Player 1's buffs once; the game runs.", 2,
        {"code": 3, "title": "Tech practice", "want": [HERO]}),
    row("rt-eggs-off", "game", "Eggs-ercise Start with Save States Off: Player 1's buffs once.", 3,
        {"code": 1, "title": "Eggs-ercise", "want": [HERO], "off": True}),
    row("rt-btt", "btt", "Break the Targets: Placing, one target, Plus to Ready: Player 1's buffs once.", 3),
    row("rt-gte", "gte", "Guard the Edge via its wizard: both roles' buffs once before placement.", 5),
    row("rt-real-load", "real_load", "L+R+A and a Load chord 6 frames later: the load wins, buffs once each.", 3),
    row("rt-mash", "mash", "Mash out Start: Player 1's buffs once at Reload's confirmed attacker.", 4),
    row("rt-btt-ready", "btt_ready", "(a) BTT direct Ready: Player 1's buffs once; presses cannot start the clock first.", 4),
    row("rt-btt-ready-cpu", "btt_ready", "(a) BTT with the CPU shown: both roles once; the clock waits for them.", 4,
        {"show_cpu": True}),
    row("rt-mid-cast", "mid_cast_load", "(b) A real load during a running direct cast: one landing, buffs once each.", 6),
    row("rt-mash-replace", "mash_replace", "(c) Mash out, same fighter on a new CPU body: Joker once more, no Hero.", 6),
    row("rt-probe-joker", "buffs_rt_probe.py:probe_replace", "(c) probe: Joker reinstalled from the cache; gauge reads.",
        6, {"attacker": "joker", "index": 70}),
    row("rt-probe-cloud", "buffs_rt_probe.py:probe_replace", "(c) probe: Cloud reinstalled from the cache; Limit reads.",
        6, {"attacker": "cloud", "index": 59}),
]
room = {"id": "room", "start": "training", "end": "lobby", "role": "setup", "on_failure": "stop", "on": "offline",
        "reads": reads, "budget_min": 8, "recover": copy.deepcopy(recover),
        "steps": [{"run": "routes:back_to_main", "check": True, "reason": "Leave Training for the room."},
                  {"run": "routes:frontend_room", "args": {"role": "host"}, "check": True, "reason": "Host a room."},
                  {"run": "routes:to_main", "check": True, "reason": "Main Menu witnessed."},
                  {"run": "routes:bridge_alive", "check": True, "reason": "The bridge answers in the room."},
                  {"run": "routes:wireless_room", "args": {"ready_cap": 60}, "check": True,
                   "reason": "Native waiting room as host."},
                  {"gate": "lp-lobby-live"}]}
tests.append(room)
tests.append(row("rt-lobby", "lobby", "Waiting room: a Natural P1's Tech start asks nothing; the quick reset loads once.",
                 6, start="lobby", gate="lp-lobby-live"))
tests.append(row("rt-lobby-buffed", "lobby_buffed", "(d) Waiting room, Mash out puts Joker in: the partner's buffs once.",
                 6, start="lobby", gate="lp-lobby-live"))
if len(sys.argv) > 3:
    only = set(sys.argv[3].split(","))
    tests = [t for t in tests if t["id"] in only]
else:
    tests = [t for t in tests if not t["id"].startswith("rt-probe-")]
plan["rows"] = [boot, bridge, training, *tests]
(packet / "rows.json").write_text(json.dumps(plan, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
print(packet, len(plan["rows"]), "rows; nro", NRO_SHA)
