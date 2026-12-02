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


def _retry(call, *errors, tries=3, wait=2.0):
    """`call()` again after an error that names one of `errors`: the menu-open chord can land inside a Mash out hold
    (brt-2c3bf96c-xps-1: "native input 'tr-menu-open' remains unconfirmed")."""
    for left in range(tries - 1, -1, -1):
        try:
            return call()
        except RuntimeError as error:
            if not left or not any(text in str(error) for text in errors):
                raise
            time.sleep(wait)


def _stop(ctx, code, title, cap=40):
    """A on the running game's Start row is Stop (the menu stays open); then close the menu. Retried after a lost
    bridge reply or an unconfirmed menu open; a stop already done just closes."""
    _retry(lambda: _stop_once(ctx, code, title, cap), "no fenced bridge reply", "remains unconfirmed")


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


def _event_frame(line):
    match = re.search(r"\bframe=(\d+)\b", line)
    return int(match[1]) if match else None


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


def _btt_polls(lines):
    import state_gate

    polls, block = [], []
    for line in lines:
        if state_gate.BOUNDARY.search(line):
            raise RuntimeError("btt: bridge reconnected inside the timing proof")
        if start := state_gate.BEGIN.search(line):
            block = [line] if start[1] == "tr.practice" else []
        elif block:
            block.append(line)
            if state_gate.END.search(line):
                snapshot = state_gate.latest("\n".join(block), "tr.practice")
                if snapshot and snapshot["values"].get("game") == "btt":
                    frame = _event_frame(block[0])
                    values = snapshot["values"]
                    polls.append({"frame": frame if frame == _event_frame(line) else None,
                                  "phase": values.get("phase"), "attempt_frames": values.get("attempt.frames"),
                                  "rev": snapshot["rev"]})
                block = []
    return polls


def _btt_timing(lines, want):
    def cast_frames(pattern, name):
        events = [((int(m[1]), m[2]), _event_frame(line)) for line in lines if (m := pattern.search(line))]
        if sorted(role for role, _ in events) != sorted(map(tuple, want)) or any(f is None for _, f in events):
            raise RuntimeError(f"btt: expected one guest frame for each {name}: {events}")
        return dict(events)

    begins = cast_frames(BEGIN, "buff_begin")
    dones = cast_frames(BUFF, "buff_done")
    if any(begins[role] >= dones[role] for role in begins):
        raise RuntimeError(f"btt: expected each cast to complete after it began: {begins}, {dones}")
    last_done = max(dones.values())
    polls = _btt_polls(lines)
    live = next((p for p in polls if p["phase"] == "live"), None)
    if live is None or live["frame"] is None:
        raise RuntimeError("btt: no guest-frame-tagged first Live read after the presses")
    age = live["attempt_frames"]
    if age is None or not age.isdecimal():
        raise RuntimeError("btt: first Live read has no valid attempt.frames")
    # The first counted fighter tick shows age 1, so subtracting the age yields the preceding frame.
    clock_boundary = live["frame"] - int(age)
    if clock_boundary < last_done:
        raise RuntimeError(f"btt: first counted frame {clock_boundary + 1} was at or before last buff_done {last_done}")
    ready = [p for p in polls if p["phase"] == "ready" and p["attempt_frames"] == "0"
             and p["frame"] is not None and any(begin <= p["frame"] < dones[role] for role, begin in begins.items())]
    if not ready:
        raise RuntimeError("btt: no guest-frame-tagged Ready read with attempt.frames=0 during a cast")
    return {"polls": polls, "ready_during_cast": ready, "first_live": live, "first_counted_frame": clock_boundary + 1,
            "buff_begin_frames": {f"{e}:{k}": frame for (e, k), frame in begins.items()},
            "buff_done_frames": {f"{e}:{k}": frame for (e, k), frame in dones.items()}, "last_buff_done_frame": last_done}


def btt_ready(ctx, show_cpu=False):
    """(a) Break the Targets, direct start: Placing, one target, then one macro: Plus enters Ready and Up taunt is
    pressed every 8 frames from frame 12 to 300 (any press starts the clock in Ready). The configured roles (Player 1;
    the CPU too when "CPU during a game" shows it) get their buffs once. Guest frames show Ready with zero attempt
    frames during a cast, then the first counted clock frame after the final buff_done."""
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
        lines = []
        while time.monotonic() - t0 < 7.0:
            ctx.check_stop()
            _practice(ctx)
            lines.extend(cursor.read())
        ctx.runner.wait_macro(ctx.on, 12)
        ctx.call("input.reset", {})
        lines.extend(cursor.read())
        found = _hits(BUFF, lines)
        still = str(ctx.shot(f"btt-ready-{int(show_cpu)}"))
        evidence = _expect(title, found, want, lines, {"still": still, "show_cpu": show_cpu})
        evidence.update(_btt_timing(lines, want))
        return _save(ctx, f"btt-ready-{int(show_cpu)}", evidence)
    finally:
        _stop(ctx, 2, title)
        if show_cpu:
            routes.tr_settings(ctx, values={"practice_cpu": [1, 0]})
            routes.tr_close(ctx)


def mid_cast_load(ctx, offsets=(6, 10, 16, 24, 32)):
    """(b) A real load arriving while a direct cast runs: Save, then one macro per try (L+R+A, the Load chord `n`
    frames later) until both direct steps begin one frame before the load. Each role then begins and completes a fresh
    buff step before the one landing."""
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
        load_frame = _event_frame(lines[at]) if at is not None else None
        direct_frames = [_event_frame(line) for line in before if BEGIN.search(line)]
        matched = (sorted(begun) == [HERO, JOKER] and not done_before and load_frame is not None
                   and direct_frames == [load_frame - 1] * 2)
        landed_at = next((i for i, line in enumerate(after) if LOADED.search(line)), len(after))
        settled = after[:landed_at]
        fresh = []
        for i, line in enumerate(settled):
            if BUFF.search(line) and _hits(BUFF, [line])[0] in _hits(BEGIN, settled[:i]):
                fresh.extend(_hits(BUFF, [line]))
        tried = {"load_at": load_at, "load_request": at is not None, "begun_before": begun, "done_before": done_before,
                 "running_at_load": begun if matched else [], "load_frame": load_frame, "fresh_steps": fresh,
                 "begun_after": _hits(BEGIN, after), "done_after": _hits(BUFF, after),
                 "landed": sum(1 for line in after if LOADED.search(line)), "lines": lines[-60:]}
        tries.append(tried)
        if matched:
            break
        time.sleep(2.0)
    last = tries[-1]
    still = str(ctx.shot("mid-cast-landed"))
    evidence = _save(ctx, "mid-cast-load", {"tries": tries, "still": still})
    if not last["running_at_load"]:
        raise RuntimeError(f"mid-cast: no try had a direct cast running at the load: {[t['load_at'] for t in tries]}")
    if (last["landed"] != 1 or sorted(last["fresh_steps"]) != [HERO, JOKER] or sorted(last["begun_after"]) != [HERO, JOKER]
            or sorted(last["done_after"]) != [HERO, JOKER]):
        raise RuntimeError(f"mid-cast: landed {last['landed']}, buff_done after the load {last['done_after']}")
    return evidence


def _one_hot(length, index):
    return [1 if i == index else 0 for i in range(length)]


def mash_replace(ctx):
    """(c) A Mario save rewinds a failed attempt to Choose. The latched Joker pick installs a new Joker."""
    idle(ctx)
    routes.set_cpu(ctx, "Mario")
    routes.tr_close(ctx)
    routes.chord(ctx, "tr-save", expect=SAVED, source="bridge_log")
    title = "Mash out"
    cursor = _mark(ctx)
    _start(ctx, 4, title)
    try:
        first, lines = _gather(ctx, cursor, 2, 60, settle=5.0)
        _expect("mash start", first, [HERO, JOKER], lines)
        _retry(lambda: routes.set_cpu(ctx, "Mario"), "remains unconfirmed")
        routes.tr_close(ctx)
        ctx.runner._state_block(ctx.on, "tr.practice", 10,
                                lambda b: (b["values"].get("phase") == "failed", "fighter change failed the attempt"))
        cursor = _mark(ctx)
        routes.chord(ctx, "tr-load", expect=LOADED.pattern, source="bridge_log")
        lines = _read_for(cursor, 20, ctx)
        landings = [i for i, line in enumerate(lines) if LOADED.search(line)]
        if len(landings) != 1:
            raise RuntimeError(f"mash replace: expected one Mario save landing; saw {len(landings)}")
        after = lines[landings[0] + 1:]
        evidence = _expect("replacement Joker", _hits(BUFF, after), [JOKER], after)
        if _hits(BEGIN, after) != [JOKER]:
            raise RuntimeError("mash replace: expected one fresh CPU Joker after the Mario save landed")
        return _save(ctx, "mash-replace", dict(evidence, start=first, still=str(ctx.shot("mash-replaced"))))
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
    if found != [[4, "Joker"]] or _hits(BEGIN, lines) != found:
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
