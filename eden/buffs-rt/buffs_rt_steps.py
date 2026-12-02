"""buffs-rt Eden rows (2026-12-02): a drill start applies the selected buffs once, before the drill acts.

P1 Hero with all four spells ticked and CPU Joker with Arsene ticked (settings fixture). The release NRO, with the bridge
subscribed, exports `[TrainingRooms] state buff_done entry=<e> kind=<k>` when a role's buff step completes; each row
marks the bridge log, starts its game the way a player does, counts those lines and stops the game again. A role whose
fighter has no buff selected asks for nothing (no hold), so Natural is checked by absence.
"""
import json
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import routes

BUFF = re.compile(r"\[TrainingRooms\] state buff_done entry=(\d+) kind=(\w+)")
LOAD = re.compile(r"\[TrainingRooms\] state load_request entry=\d+")
LOADED = re.compile(r"\[TrainingRooms\] save_state loaded")
SAVED = r"\[TrainingRooms\] state saved slot=\d+ entry=\d+"
HERO, JOKER = [0, "Hero"], [1, "Joker"]
ON, OFF = [1, 0], [0, 1]


def _save(ctx, name, value):
    path = Path(ctx.row_dir) / f"{name}.json"
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2, default=str) + "\n", encoding="utf-8")
    return value


def _mark(ctx):
    cursor = routes._log_cursor(ctx, "bridge_log")
    cursor.mark()
    return cursor


def _gather(ctx, cursor, want, cap, settle=3.0):
    """The bridge lines after the mark: until `want` buff_done lines arrived and `settle` s passed (a second
    application would show), or `cap` s."""
    lines, found, until, quiet = [], [], time.monotonic() + cap, None
    while time.monotonic() < until:
        ctx.check_stop()
        for line in cursor.read():
            lines.append(line)
            match = BUFF.search(line)
            if match:
                found.append([int(match.group(1)), match.group(2)])
        if quiet is None and len(found) >= want:
            quiet = time.monotonic()
        if quiet is not None and time.monotonic() - quiet >= settle:
            break
        time.sleep(0.1)
    return found, lines


def _expect(name, found, want, lines, extra=None):
    evidence = {"buff_done": found, "expected": want, "lines": [l for l in lines if "[TrainingRooms]" in l][-40:]}
    evidence.update(extra or {})
    if sorted(found) != sorted(want):
        raise RuntimeError(f"{name}: expected buff_done {want} once each; saw {found}")
    return evidence


def _menu(ctx, code, cap):
    io = routes.BridgePickerIO(ctx)
    until = time.monotonic() + cap
    menu, _ = routes._open_menu(io, until, "fighters_stages")
    return io, until, routes._navigate_menu(io, menu, "fighters_stages", routes._tr_path([f"game.{code}", f"start.{code}"]), until)


def _start(ctx, code, title, cap=40):
    """Start a practice game from its Start row (A closes the menu and the close starts it); wait until it runs."""
    io, until, menu = _menu(ctx, code, cap)
    if menu.values.get("game.running") != "0":
        raise RuntimeError(f"FIXTURE: a practice game already runs: {menu.values.get('game')!r}")
    menu = routes._tr_input(io, menu, "tap-a1", until, opened=False)
    running = lambda s: s.values.get("open") == "0" and s.values.get("game") == title and s.values.get("game.running") == "1"
    if not running(menu) and routes._try_tr_condition(io, menu, until, running) is None:
        raise RuntimeError(f"{title} did not start")


def _stop(ctx, code, title, cap=40):
    """A on the running game's Start row is Stop (the menu stays open); then close the menu. One retry after a lost
    bridge reply (rt-btt in brt-76d22682-xps-1 lost one while opening the menu); a stop already done just closes."""
    try:
        _stop_once(ctx, code, title, cap)
    except RuntimeError as error:
        if "no fenced bridge reply" not in str(error):
            raise
        time.sleep(1.0)
        _stop_once(ctx, code, title, cap)


def _stop_once(ctx, code, title, cap):
    io, until, menu = _menu(ctx, code, cap)
    if menu.values.get("game") == title and menu.values.get("game.running") == "1":
        menu = routes._tr_input(io, menu, "tap-a1", until)
        stopped = lambda s: s.values.get("game.running") == "0"
        if not stopped(menu) and routes._try_tr_condition(io, menu, until, stopped) is None:
            raise RuntimeError(f"{title} did not stop")
    routes.tr_close(ctx)


CODES = {"Eggs-ercise": 1, "Break the Targets": 2, "Tech practice": 3, "Mash out": 4, "Parry practice": 5,
         "Guard the Edge": 6, "Juggler": 7, "Ledge Trap": 8}


def idle(ctx, cap=40):
    """Idle Training: a running practice game is stopped through its own Start row, then the menu closed."""
    io = routes.BridgePickerIO(ctx)
    values = routes._tr_current(io, time.monotonic() + cap).values
    title = values.get("game")
    if values.get("game.running") == "1" and title in CODES:
        _stop(ctx, CODES[title], title)
    return routes.tr_idle(ctx)


def _tap(ctx, name):
    routes.play(ctx, name, among=("tap-a1", "tap-plus1"), requalify=routes.macro_gate.BLIND)


def lra(ctx):
    """Training's L+R+A with no game running: the passed reset applies both roles' buffs once."""
    routes.tr_idle(ctx)
    cursor = _mark(ctx)
    routes.chord(ctx, "reset-lra")
    found, lines = _gather(ctx, cursor, 2, 20)
    still = str(ctx.shot("lra-after"))
    return _save(ctx, "lra", _expect("lra", found, [HERO, JOKER], lines, {"still": still}))


def game(ctx, code, title, want, off=False):
    """Start a P1-only game (Tech, Eggs-ercise) from its menu row: Player 1's buffs once, the game runs after them.
    `off`: Save States is Off for the start (the direct buffs still apply)."""
    routes.tr_idle(ctx)
    if off:
        routes.tr_settings(ctx, values={"save_state_enable": OFF})
        routes.tr_close(ctx)
    try:
        cursor = _mark(ctx)
        _start(ctx, code, title)
        found, lines = _gather(ctx, cursor, len(want), 25)
        still = str(ctx.shot(f"{code}-after-start"))
        return _save(ctx, f"game-{code}", _expect(title, found, want, lines, {"still": still, "save_states_off": off}))
    finally:
        _stop(ctx, code, title)
        if off:
            routes.tr_settings(ctx, values={"save_state_enable": ON})
            routes.tr_close(ctx)


def btt(ctx):
    """Break the Targets: Start opens Placing (no layout yet: no buffs); one red target and Plus enter Ready directly
    (no course restore): Player 1's buffs once, before the first input can start the clock."""
    routes.tr_idle(ctx)
    title = "Break the Targets"
    _start(ctx, 2, title)
    time.sleep(1.5)
    cursor = _mark(ctx)
    _tap(ctx, "tap-a1")
    time.sleep(0.6)
    _tap(ctx, "tap-plus1")
    try:
        found, lines = _gather(ctx, cursor, 1, 25)
        still = str(ctx.shot("btt-ready"))
        return _save(ctx, "btt", _expect(title, found, [HERO], lines, {"still": still}))
    finally:
        _stop(ctx, 2, title)


def gte(ctx):
    """Guard the Edge through its wizard: the run binds with the wizard, the confirmed Preview starts placement and
    both roles' buffs apply once before it."""
    routes.tr_idle(ctx)
    routes.wizard_place(ctx, "Guard the Edge")
    cursor = _mark(ctx)
    routes.drill_start(ctx, "Guard the Edge")
    try:
        found, lines = _gather(ctx, cursor, 2, 30)
        still = str(ctx.shot("gte-after-start"))
        return _save(ctx, "gte", _expect("Guard the Edge", found, [HERO, JOKER], lines, {"still": still}))
    finally:
        routes.drill_stop(ctx, "Guard the Edge")


def mash(ctx):
    """Mash out: at Reload's confirmed attacker, Player 1's buffs once (the CPU's only when the attacker is Joker)."""
    routes.tr_idle(ctx)
    title = "Mash out"
    cursor = _mark(ctx)
    _start(ctx, 4, title)
    try:
        found, lines = _gather(ctx, cursor, 1, 60, settle=5.0)
        cpu = [entry for entry in found if entry[0] != 0]
        still = str(ctx.shot("mash-after-reload"))
        want = [HERO] + ([JOKER] if cpu == [JOKER] else [])
        return _save(ctx, "mash", _expect(title, found, want, lines, {"still": still}))
    finally:
        _stop(ctx, 4, title)


def _composed(ctx, load_at):
    """One macro: L then L+R+A (the reset-lra chord), and the Load chord `load_at` frames after L+R+A."""
    def events(name):
        path, _, _ = routes.macro_file(name)
        return json.loads(Path(path).read_text())
    reset, load = events("reset-lra"), events("tr-load")
    shifted = [dict(event, frame=event["frame"] + 1 + load_at) for event in load["events"]]
    reset["events"] = [e for e in reset["events"] if e["frame"] < shifted[0]["frame"]] + shifted
    reset["duration_frames"] = shifted[-1]["frame"] + 20
    reset["name"] = f"buffs-rt-lra-then-load-{load_at}"
    path = Path(ctx.row_dir) / f"{reset['name']}.edenmacro.json"
    path.write_text(json.dumps(reset))
    return path


def real_load(ctx, load_at=6):
    """A real load during a direct cast: Save, then L+R+A (both roles' buffs asked for) and the Load chord a few frames
    later in one macro. The load wins on acceptance: no direct buff_done before its load_request, the load's own
    buffs once each after it, one restored landing."""
    routes.tr_idle(ctx)
    routes.chord(ctx, "tr-save", expect=SAVED, source="bridge_log")
    time.sleep(1.0)
    path = _composed(ctx, load_at)
    cursor = _mark(ctx)
    ctx.call("macro.play", {"path": str(path)})
    ctx.runner.wait_macro(ctx.on, 12)
    ctx.call("input.reset", {})
    found, lines = _gather(ctx, cursor, 2, 25, settle=4.0)
    at = next((i for i, line in enumerate(lines) if LOAD.search(line)), None)
    before = [line for line in lines[:at or 0] if BUFF.search(line)]
    landed = sum(1 for line in lines if LOADED.search(line))
    still = str(ctx.shot("real-load-landed"))
    evidence = _expect("real load", found, [HERO, JOKER], lines,
                       {"still": still, "load_at_frames_after_lra": load_at, "buff_done_before_load": before,
                        "restored": landed, "macro": path.name})
    _save(ctx, "real-load", evidence)
    if at is None or before or landed != 1:
        raise RuntimeError(f"real load: load_request at={at}, buff_done before it={before}, landed={landed}")
    return evidence


def lobby(ctx):
    """The waiting room (Local Wireless host, Player 1 Mario, the practice partner Joker at entry 4): Tech with a Natural
    Player 1 starts at once with no buffs and no hold; the room's L+R+A quick reset is one load whose own step buffs
    the partner once."""
    cursor = _mark(ctx)
    routes.tr_menu_in_room(ctx, page="fighters_stages", path=["game.3", "start.3"], then="press")
    found, lines = _gather(ctx, cursor, 1, 6, settle=0)
    routes.tr_menu_in_room(ctx, page="fighters_stages", path=["game.3", "start.3"], then="press")
    routes.tr_menu_in_room(ctx, then="close")
    if found:
        raise RuntimeError(f"lobby: a Natural Player 1 got buffs at a Tech start: {found}")
    cursor = _mark(ctx)
    ctx.play("lobby-reset-lra")
    partner, lines = _gather(ctx, cursor, 1, 25, settle=4.0)
    landed = sum(1 for line in lines if LOADED.search(line))
    still = str(ctx.shot("lobby-after-reset"))
    evidence = {"tech_natural_buff_done": found, "reset_buff_done": partner, "restored": landed, "still": still,
                "lines": [l for l in lines if "[TrainingRooms]" in l][-40:]}
    _save(ctx, "lobby", evidence)
    if landed != 1 or partner not in ([], [[4, "Joker"]]):
        raise RuntimeError(f"lobby: quick reset landed {landed} times, partner buff_done {partner}")
    return evidence
