"""buffs-rt probe (2026-12-02, coordinator 09:3xZ): does a Mash out attacker reinstalled from the fighter cache keep its
buff state? Diag NRO from p23/buffs-rt-probe 44b6131e (never merged): `diag-pos.req` also prints
`state probe entry= kind= obj= acc= f4c= f4d= e0= e2= c5=` for Joker and Cloud (R1: Joker REBEL_GAUGE 0x4D and
DOYLE_EXIST 0x200000E2; Cloud LIMIT_GAUGE 0x4C, LIMIT_BREAK 0x200000E0, LIMIT_BREAK_CLEAR_FRAME 0x100000C5).

Path (buffs-astra's (c)): CPU Mario, Save; Mash out with the attacker installs it (start buffs both); CPU set to Mario
mid-run; the Mario save loads; Mash out reinstalls the latched attacker. Reads: twice before the switch, once on Mario,
twice after the reinstall, with a still before and after. The row records; it does not judge.
"""
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import buffs_rt_steps as s
import routes

PROBE = re.compile(r"state probe entry=(\d+) kind=(\d+) obj=(0x[0-9a-f]+) acc=(0x[0-9a-f]+) f4c=(\S+) f4d=(\S+) "
                   r"e0=(\w+) e2=(\w+) c5=(-?\d+)")
ROLE = re.compile(r"cpu_event role entry=1 .*kind=(\d+) .*accessor=(0x[0-9a-f]+)")


def _dump(ctx, cap=6.0):
    """One diag dump: the probe lines (and the two `state pos` lines that mark a complete dump)."""
    request = routes.instance_path(ctx, "settings").parent / "diag-pos.req"
    cursor = routes._log_cursor(ctx, "diag_log")
    cursor.mark()
    request.write_text("")
    got, until = [], time.monotonic() + cap
    while time.monotonic() < until:
        ctx.check_stop()
        got += [line for line in cursor.read() if "[TrainingRooms] state " in line]
        if sum(1 for line in got if "state pos " in line) >= 2:
            time.sleep(0.3)
            got += [line for line in cursor.read() if "[TrainingRooms] state " in line]
            break
        time.sleep(0.1)
    probes = [m.groups() for m in map(PROBE.search, got) if m]
    pos = [line[line.index("state pos"):][:120] for line in got if "state pos " in line]
    return {"t": round(time.monotonic(), 2), "probe": probes, "pos": pos}


def probe_replace(ctx, attacker, index):
    out = {"attacker": attacker}
    routes.tr_idle(ctx)
    routes.tr_settings(ctx, values={"mashout_attacker": [1 if i == index else 0 for i in range(123)]})
    routes.tr_close(ctx)
    routes.set_cpu(ctx, "Mario")
    routes.tr_close(ctx)
    routes.chord(ctx, "tr-save", expect=s.SAVED, source="bridge_log")
    title = "Mash out"
    log = s._mark(ctx)
    s._start(ctx, 4, title)
    try:
        first, lines = s._gather(ctx, log, 2, 60, settle=1.0)
        out["start_buff_done"] = first
        out["read_a1"] = _dump(ctx)
        time.sleep(1.0)
        out["read_a2"] = _dump(ctx)
        out["still_before_switch"] = str(ctx.shot(f"probe-{attacker}-before-switch"))
        routes.set_cpu(ctx, "Mario")
        routes.tr_close(ctx)
        out["read_mario"] = _dump(ctx)
        try:
            ctx.runner._state_block(ctx.on, "tr.practice", 10,
                                    lambda b: (b["values"].get("phase") == "failed", "fighter change failed the attempt"))
            out["phase_failed"] = True
        except Exception as error:  # recorded: the reinstall path needs the failed attempt
            out["phase_failed"] = str(error)[:200]
        cursor = s._mark(ctx)
        routes.chord(ctx, "tr-load", expect=s.LOADED.pattern, source="bridge_log")
        lines = s._read_for(cursor, 3.0, ctx)
        out["read_b1"] = _dump(ctx)
        out["still_after_reinstall"] = str(ctx.shot(f"probe-{attacker}-after-reinstall"))
        time.sleep(1.0)
        out["read_b2"] = _dump(ctx)
        lines += s._read_for(cursor, 3.0, ctx)
        keep = ("buff_", "save_state loaded", "cpu_event role", "load_request")
        out["after_load"] = [re.sub(r" wall=\d+| ev=\d+", "", l) for l in lines if any(k in l for k in keep)][-40:]
        out["roles_after_load"] = [m.groups() for m in map(ROLE.search, lines) if m]
        out["buff_begin_after_load"] = s._hits(s.BEGIN, lines)
        out["buff_done_after_load"] = s._hits(s.BUFF, lines)
        return out
    finally:
        s._save(ctx, f"probe-{attacker}", out)
        s._stop(ctx, 4, title)
