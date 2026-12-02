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
BEGIN = re.compile(r"\[TrainingRooms\] state buff_begin entry=(\d+) kind=(\w+)")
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


def _menu(ctx, code, cap, row=None):
    io = routes.BridgePickerIO(ctx)
    until = time.monotonic() + cap
    menu, _ = routes._open_menu(io, until, "fighters_stages")
    path = routes._tr_path([f"game.{code}", row or f"start.{code}"])
    return io, until, routes._navigate_menu(io, menu, "fighters_stages", path, until)


def _start(ctx, code, title, cap=40, row=None):
    """Start a practice game from its Start row (A closes the menu and the close starts it); wait until it runs.
    `row`: another starting row (Break the Targets' `btt_place` starts it in Placing whatever layout is saved)."""
    io, until, menu = _menu(ctx, code, cap, row)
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


def _read_for(cursor, seconds, ctx):
    """Every bridge line for `seconds`."""
    lines, until = [], time.monotonic() + seconds
    while time.monotonic() < until:
        ctx.check_stop()
        lines.extend(cursor.read())
        time.sleep(0.1)
    return lines


def _hits(pattern, lines):
    return [[int(m.group(1)), m.group(2)] for m in map(pattern.search, lines) if m]


def _practice(ctx, cap=2.0):
    block, _ = ctx.runner._state_block(ctx.on, "tr.practice", cap, lambda b: (True, "any"))
    return block.get("values", {}), block.get("rev")


def _macro(ctx, name, presses, duration):
    """A one-off macro from tap-a1's event shape: `presses` is [(frame, buttons)]."""
    path, _, _ = routes.macro_file("tap-a1")
    base = json.loads(Path(path).read_text())
    template = base["events"][0]
    base["events"] = [dict(template, frame=frame, buttons=buttons) for frame, buttons in presses]
    base["duration_frames"], base["name"] = duration, name
    out = Path(ctx.row_dir) / f"{name}.edenmacro.json"
    out.write_text(json.dumps(base))
    return out


PLUS, DUP = 1024, 8192


def btt_ready(ctx, show_cpu=False):
    """(a) Break the Targets, direct start: Placing, one target, then one macro: Plus enters Ready and Up taunt is
    pressed every 8 frames from frame 12 to 300 (any press starts the clock in Ready). The configured roles (Player 1;
    the CPU too when "CPU during a game" shows it) get their buffs once, and the clock starts only after them: the first
    `live` read of tr.practice, back-dated by its attempt frames, is not before the last buff_done was read."""
    routes.tr_idle(ctx)
    title, want = "Break the Targets", [HERO] + ([JOKER] if show_cpu else [])
    if show_cpu:
        routes.tr_settings(ctx, values={"practice_cpu": [0, 1]})
        routes.tr_close(ctx)
    try:
        # Place targets, not Start: a layout saved by an earlier run makes Start enter Ready at once (brt-611716b6-xps-1:
        # Plus then reached the native pause menu).
        _start(ctx, 2, title, row="btt_place")
        time.sleep(1.5)
        placing, _ = _practice(ctx)
        if placing.get("phase") != "placing":
            raise RuntimeError(f"FIXTURE: Place targets did not open Placing: {placing.get('game')}/{placing.get('phase')}")
        if int(placing.get("target.count") or 0) == 0:  # a saved layout already has targets; A on one would remove it
            _tap(ctx, "tap-a1")
            time.sleep(0.6)
        presses = [(0, 0), (1, PLUS), (5, 0)]
        for frame in range(12, 300, 8):
            presses += [(frame, DUP), (frame + 3, 0)]
        path = _macro(ctx, f"btt-plus-taunts-{int(show_cpu)}", presses, 320)
        cursor = _mark(ctx)
        t0 = time.monotonic()
        ctx.call("macro.play", {"path": str(path)})
        polls, lines, done_at = [], [], {}
        while time.monotonic() - t0 < 7.0:
            ctx.check_stop()
            for line in cursor.read():
                lines.append(line)
                match = BUFF.search(line)
                if match:
                    done_at.setdefault(f"{match.group(1)}:{match.group(2)}", round(time.monotonic() - t0, 3))
            values, rev = _practice(ctx)
            polls.append({"t": round(time.monotonic() - t0, 3), "game": values.get("game"), "phase": values.get("phase"),
                          "attempt_frames": values.get("attempt.frames"), "rev": rev})
        ctx.runner.wait_macro(ctx.on, 12)
        ctx.call("input.reset", {})
        found = _hits(BUFF, lines)
        live = next((p for p in polls if p["phase"] in ("live", "done")), None)
        try:
            frames = int(live["attempt_frames"]) if live else None
        except (TypeError, ValueError):
            frames = None
        clock_start = None if live is None else round(live["t"] - (frames or 0) / 60, 3)
        last_done = max(done_at.values()) if len(done_at) >= len(want) else None
        ready_while_pressing = [p for p in polls if p["phase"] == "ready" and p["t"] >= 0.35]
        still = str(ctx.shot(f"btt-ready-{int(show_cpu)}"))
        evidence = _expect(title, found, want, lines,
                           {"still": still, "show_cpu": show_cpu, "polls": polls, "buff_done_read_at": done_at,
                            "first_live": live, "clock_start_estimate": clock_start, "last_buff_done_read": last_done,
                            "ready_reads_while_pressing": len(ready_while_pressing)})
        _save(ctx, f"btt-ready-{int(show_cpu)}", evidence)
        if live is None:
            raise RuntimeError("btt: the clock never started after the buffs (presses ran to frame 300)")
        if last_done is None or clock_start < last_done - 0.3:
            raise RuntimeError(f"btt: clock started at ~{clock_start}s, before the last buff_done read at {last_done}s")
        if not ready_while_pressing:
            raise RuntimeError("btt: no Ready read while the presses were landing")
        return evidence
    finally:
        _stop(ctx, 2, title)
        if show_cpu:
            routes.tr_settings(ctx, values={"practice_cpu": [1, 0]})
            routes.tr_close(ctx)


def mid_cast_load(ctx, offsets=(6, 10, 16, 24, 32)):
    """(b) A real load arriving while a direct cast runs: Save, then one macro per try (L+R+A, the Load chord `n`
    frames later) until a direct `buff_begin` precedes the `load_request` with no `buff_done` of that role between
    them. Then: one landing, and Hero's and Joker's buffs once each after the load request."""
    routes.tr_idle(ctx)
    routes.chord(ctx, "tr-save", expect=SAVED, source="bridge_log")
    time.sleep(1.0)
    tries = []
    for load_at in offsets:
        path = _composed(ctx, load_at)
        cursor = _mark(ctx)
        ctx.call("macro.play", {"path": str(path)})
        ctx.runner.wait_macro(ctx.on, 12)
        ctx.call("input.reset", {})
        lines = [l for l in _read_for(cursor, 7.0, ctx) if "[TrainingRooms]" in l]
        at = next((i for i, line in enumerate(lines) if LOAD.search(line)), None)
        before, after = (lines[:at], lines[at:]) if at is not None else (lines, [])
        begun, done_before = _hits(BEGIN, before), _hits(BUFF, before)
        running = [b for b in begun if b not in done_before]
        tried = {"load_at": load_at, "load_request": at is not None, "begun_before": begun, "done_before": done_before,
                 "running_at_load": running, "done_after": _hits(BUFF, after),
                 "landed": sum(1 for line in after if LOADED.search(line)), "lines": lines[-60:]}
        tries.append(tried)
        if running:
            break
        time.sleep(2.0)
    last = tries[-1]
    still = str(ctx.shot("mid-cast-landed"))
    evidence = _save(ctx, "mid-cast-load", {"tries": tries, "still": still})
    if not last["running_at_load"]:
        raise RuntimeError(f"mid-cast: no try had a direct cast running at the load: {[t['load_at'] for t in tries]}")
    if last["landed"] != 1 or sorted(last["done_after"]) != sorted([HERO, JOKER]):
        raise RuntimeError(f"mid-cast: landed {last['landed']}, buff_done after the load {last['done_after']}")
    return evidence


def _one_hot(length, index):
    return [1 if i == index else 0 for i in range(length)]


def mash_replace(ctx):
    """(c) Mash out with Joker as the attacker (fixture) and CPU Joker: the start buffs both once. Then the CPU is
    changed to Mario mid-run; Mash out puts a new Joker body back (same fighter, new body): Joker's buffs once more,
    Hero's not again."""
    routes.tr_idle(ctx)
    title = "Mash out"
    cursor = _mark(ctx)
    _start(ctx, 4, title)
    try:
        first, lines = _gather(ctx, cursor, 2, 60, settle=5.0)
        _expect("mash start", first, [HERO, JOKER], lines)
        cursor = _mark(ctx)
        swap_error = None
        try:
            routes.set_cpu(ctx, "Mario")
        except Exception as error:  # Mash out puts Joker back at once: the route's own read-back can race it
            swap_error = str(error)[:300]
        routes.tr_close(ctx)
        second, lines2 = _gather(ctx, cursor, 1, 90, settle=6.0)
        begun = _hits(BEGIN, lines2)
        still = str(ctx.shot("mash-replaced"))
        evidence = _save(ctx, "mash-replace", {"start": first, "after_replacement": second, "begun": begun,
                                               "set_cpu_error": swap_error, "still": still,
                                               "lines": [l for l in lines2 if "[TrainingRooms]" in l][-60:]})
        if second != [JOKER]:
            raise RuntimeError(f"mash replace: expected Joker's buffs once and no Hero recast; saw {second}")
        return evidence
    finally:
        _stop(ctx, 4, title)


def lobby_buffed(ctx):
    """(d) The waiting room with a buffed fighter: Mash out (attacker Joker) puts Joker in as the practice partner;
    the partner's buffs apply once at Reload (Player 1 Simon is Natural: nothing)."""
    cursor = _mark(ctx)
    routes.tr_menu_in_room(ctx, page="fighters_stages", path=["game.4", "start.4"], then="press")
    routes.tr_menu_in_room(ctx, then="close")
    found, lines = _gather(ctx, cursor, 1, 120, settle=6.0)
    still = str(ctx.shot("lobby-buffed"))
    evidence = {"buff_done": found, "begun": _hits(BEGIN, lines), "still": still,
                "lines": [l for l in lines if "[TrainingRooms]" in l][-60:]}
    _save(ctx, "lobby-buffed", evidence)
    routes.tr_menu_in_room(ctx, page="fighters_stages", path=["game.4", "start.4"], then="press")
    routes.tr_menu_in_room(ctx, then="close")
    if len(found) != 1 or found[0][1] != "Joker":
        raise RuntimeError(f"lobby: expected the partner Joker's buffs once; saw {found}")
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
