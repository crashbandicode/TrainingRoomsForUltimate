"""Eden packet entrypoints for exact-release, read-only native evidence."""
import json
import math
import sys
from pathlib import Path

import film
import routes

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_evidence
import steps


def need_trace(ctx):
    config = json.loads((Path(ctx.runner.out).parent / "config.json").read_bytes())
    symbols = config["instances"][0].get("trace", {}).get("symbols", [])
    elf = [item["elf"] for item in symbols if item.get("module") == "libtraining_rooms.nro"]
    expected = ctx.runner.plan["target"]["plugin"]["elf_sha256"]
    if len(elf) != 1 or release_evidence.digest(elf[0]) != expected:
        raise RuntimeError("Eden trace symbols must bind the exact linked release ELF")
    path = ctx.instance.get("trace_jsonl")
    if not path or not Path(path).is_file():
        raise RuntimeError("The owned Eden instance lacks its preconfigured persistent native trace")
    reply = ctx.call("settings.get", {"key": "core.use_gdbstub"}) or {}
    if str(reply.get("value")).lower() != "false":
        raise RuntimeError("The GDB stub must be off for persistent native tracing")
    return path


def install_guard(ctx, *, waiting=False):
    release_evidence.require_live_spec(ctx)
    need_trace(ctx)
    return steps.install_guard(ctx, waiting=waiting, trace_only=True)


def start_title(ctx):
    release_evidence.require_live_spec(ctx)
    need_trace(ctx)
    routes.load_game(ctx, min_fps=1, cap=420)
    routes.bridge_on(ctx)
    routes.bridge_alive(ctx)
    return routes.to_main(ctx)


def setup_training(ctx, *, waiting=False):
    if not waiting:
        return release_evidence.run(ctx, "setup_training")
    routes.reach_training(ctx, p1="Mario", cpu="Mario", stage="Battlefield", cap=240)
    routes.tr_settings(ctx, values={**steps.RECORD_SETTINGS, "lobby_practice": [1, 0]})
    routes.tr_close(ctx)
    return steps.sample(steps.menu(ctx, scene="training", open="0", **steps.RECAPTURE))


def recording_reset(ctx, *, scene, role, label):
    if scene != "lobby":
        return release_evidence.run(ctx, "recording_reset", scene=scene, role=role, label=label)
    if role != "player":
        raise RuntimeError("The one-seat Local Wireless route requires the P1 role")
    return waiting_reset(ctx, label)


def native_p1(ctx):
    """Read the P1 body with the fresh complete Bridge v2 fighters request."""
    bridge = routes._switch_hw()
    run = routes.instance_path(ctx, "bridge_log").parent
    body = bridge.fighters_now(run, cap=4).get(0)
    if not body or not all(math.isfinite(body.get(axis, math.nan)) for axis in ("x", "y", "lr")):
        raise RuntimeError("No fresh complete native P1 body")
    return body


def waiting_reset(ctx, label):
    baseline = steps.inventory(ctx)
    owner = steps.solo_room(ctx)
    initial = steps.menu(ctx, scene="lobby", open="0", **steps.RECAPTURE)
    home = native_p1(ctx)
    steps.same_boot(owner, initial)
    film.fullscreen(ctx)
    with film.take(ctx, label, cap=75, stop_after_body=True, backend="native") as cue:
        active = steps.start_take(ctx, "player", "lobby")
        steps.same_boot(initial, active)
        ctx.stick(.75, 0, ms=270)
        moved = native_p1(ctx)
        if moved["kind"] != home["kind"] or abs(moved["x"] - home["x"]) < 2:
            raise RuntimeError("The active waiting take did not move its P1 fighter")
        cue("active-before-reset")
        ctx.shot(label + "-active")
        routes.play(ctx, "reset-lra")
        inactive = steps.observe(ctx, "tr.menu", {"scene": "lobby", **steps.RECAPTURE}, after=active)
        steps.same_boot(active, inactive)
        restored = native_p1(ctx)
        if restored["kind"] != home["kind"] or not all(
            math.isclose(restored[axis], home[axis], abs_tol=2.0) for axis in ("x", "y")
        ):
            raise RuntimeError("The waiting L+R+A chord did not restore the original P1 location")
        steps.same_boot(owner, steps.solo_room(ctx))
        cue("discarded-reset")
        ctx.shot(label + "-discarded")
        reopened = steps.read_library(ctx, "lobby", inactive)
    return steps.save(ctx, label, {"owner": steps.sample(owner), "active": steps.sample(active),
                       "inactive": steps.sample(inactive), "library": reopened,
                       "home": home, "moved": moved, "restored": restored,
                       "files": steps.unchanged(ctx, baseline, label)})


def open_waiting(ctx):
    return steps.open_waiting(ctx)


def end_waiting(ctx):
    return steps.end_waiting(ctx)


def quit_and_return(ctx):
    return release_evidence.run(ctx, "quit_and_return")


def prepare_ko_save(ctx):
    return release_evidence.run(ctx, "prepare_ko_save")


def external_load(ctx):
    return release_evidence.run(ctx, "external_load")


def climbers_human(ctx):
    return release_evidence.run(ctx, "climbers_human")


def climbers_player_record_play(ctx):
    return release_evidence.run(ctx, "climbers_player_record_play")


def climbers_record_play(ctx):
    return release_evidence.run(ctx, "climbers_record_play")


def climbers_reaction(ctx):
    return release_evidence.run(ctx, "climbers_reaction")


def climbers_solo(ctx):
    return release_evidence.run(ctx, "climbers_solo")


def climbers_live_loss(ctx):
    return release_evidence.run(ctx, "climbers_live_loss")


def cpu_lockout(ctx):
    return release_evidence.run(ctx, "cpu_lockout")


def prepare_ko(ctx):
    return release_evidence.run(ctx, "prepare_ko")


def local_smash_ko(ctx, stock_route=None, attended=None):
    return release_evidence.run(ctx, "local_smash_ko", stock_route=stock_route, attended=attended)
