
"""Walk the grouped Break the Targets menu through the public bridge and native input."""
from hashlib import file_digest
import json
from pathlib import Path
import time

import film
import routes


GAME = "game.2"
PAGE = "fighters_stages"
FRESH = ("btt_record_trace", "btt_projectiles")
RECORDED = ("btt_record_trace", "btt_review_trace", "btt_requirement", "btt_projectiles",
            "btt_wrong_flash", "btt_accuracy")


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def prepare(ctx):
    plan = ctx.runner.plan["target"]["plugin"]
    run = Path(ctx.runner.out).parent
    config = json.loads((run / "config.json").read_text(encoding="utf-8"))
    card = config["card_lineup"]
    if not card.get("staged") or not all(card.get(key) for key in (
            "mods_files", "arcropolis_config_files", "arcropolis_resource_files")):
        raise RuntimeError("The complete card lineup was not staged")
    [instance] = [item for item in config["instances"] if item["key"] == ctx.on]
    profile = Path(ctx.instance["profile"])
    plugins = profile / "user/sdmc/atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
    actual = {p.name: digest(p) for p in plugins.glob("*.nro")}
    if actual != {p["name"]: p["sha256"] for p in instance["plugins"]}:
        raise RuntimeError("Installed Skyline files differ from the pinned lineup")
    target = plugins / "libtraining_rooms.nro"
    if actual.get(target.name) != plan["nro_sha256"] or plan["commit"][:8].encode("ascii") not in target.read_bytes():
        raise RuntimeError("Grouped menu build pin differs")
    assets = [item for item in instance["files"] if item["to"].startswith(
        ("user/sdmc/ultimate/mods/", "user/sdmc/ultimate/arcropolis/"))]
    if not assets or any(digest(profile / item["to"]) != item["sha256"] for item in assets):
        raise RuntimeError("A run-private card asset differs from its staged pin")
    routes.configure_boot(ctx, volume=0)
    routes.host_network(ctx, lan_online=False, ldn_mitm=False, room=False)
    if not ctx.instance.get("trace_jsonl"):
        raise RuntimeError("The passive Title witness requires the host base guest trace pin")
    routes._setting(ctx, "core.use_gdbstub", False)
    ctx.call("settings.save", {})
    volume = ctx.call("settings.get", {"key": "core.volume"})["value"]
    status = ctx.call("status")
    if str(volume) != "0" or status.get("running") or status.get("powered_on"):
        raise RuntimeError("Expected the owned muted frontend before game load")
    return routes._save(ctx, "muted-card-pin", {"card": card, "plugins": actual, "verified_assets": len(assets),
                                                "commit": plan["commit"], "volume": volume})


def train(ctx):
    # The passive title trace can arrive before the active visual provider.
    state(ctx, "ssbu.ui", {"observation.active": "yes"}, cap=90)
    result = routes.reach_training(ctx, p1="Pikachu", cpu="Link", stage="Battlefield", cap=240)
    binding = [int(i in (7, 9)) for i in range(16)]
    routes.tr_settings(ctx, values={"input_record": binding, "btt_start_save": [1, 0]})
    routes.tr_close(ctx)
    plan = ctx.runner.plan["target"]["plugin"]
    profile = Path(ctx.instance["profile"])
    installed = profile / "user/sdmc/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/libtraining_rooms.nro"
    with installed.open("rb") as handle:
        header = handle.read(0x60)
    if header[0x10:0x14] != b"NRO0" or digest(installed) != plan["nro_sha256"]:
        raise RuntimeError("The expected candidate is no longer in the owned run")
    build_id = header[0x40:0x60].hex()
    matching = [item for item in ctx.call("modules.list")["modules"]
                if item.get("build_id", "").lower() == build_id]
    if len(matching) != 1:
        raise RuntimeError(f"Expected one mounted candidate SDK module for {build_id}")
    return routes._save(ctx, "training-and-loaded-build", {
        "training": result, "candidate": matching[0], "nro_sha256": plan["nro_sha256"],
    })


def action(ctx, *keys):
    return routes.tr_goto(ctx, page=PAGE, path=[GAME, *keys], cap=25)


def go_menu(ctx):
    return routes._tr_current(routes.BridgePickerIO(ctx), time.monotonic() + 10)


def press(ctx, macro, menu):
    return routes._tr_input(routes.BridgePickerIO(ctx), menu, macro, time.monotonic() + 8)


def state(ctx, provider, expected, cap=6):
    def match(block):
        values = block["values"]
        return not block["filtered"] and all(values.get(k) == v for k, v in expected.items()), str(values)
    block, _ = ctx.runner._state_block(ctx.on, provider, cap, match, ask_every=.1)
    return block["values"]


def snap(ctx, cue, proof, label):
    status = ctx.call("status")
    record = ctx.call("recording.status")
    if record.get("state") != "recording":
        raise RuntimeError(f"Expected native capture at {label}: {record}")
    proof[label] = {"game_fps": status.get("game_fps"), "stats_age_ms": status.get("stats_age_ms"),
                    "frames": record.get("frames")}
    cue(label)


def walk_menu(ctx, menu, expected):
    if menu.values.get("list.count") != str(len(expected)):
        raise RuntimeError(f"Expected {len(expected)} visible rows: {menu.values}")
    collected = []
    for expected_action in expected:
        if menu.values["action"] != expected_action:
            raise RuntimeError(f"Expected {expected_action} but saw {menu.values}")
        collected.append(menu.values)
        if expected_action != expected[-1]:
            menu = press(ctx, "main-menu-down", menu)
    return collected, menu


def groups(ctx):
    action(ctx, "start.2")
    proof = {}
    with film.take(ctx, "menu-groups", cap=120, stop_after_body=True, backend="native", fps=60) as cue:
        top = go_menu(ctx)
        snap(ctx, cue, proof, "six-rows")
        proof["top-still"] = str(ctx.shot("six-rows"))
        names = ("start.2", "btt_place", "btt_paths", "btt_hitboxes", "btt_layouts", "btt_run_settings")
        proof["top"], _ = walk_menu(ctx, top, names)
        for parent, expected in [
            ("btt_paths", ("btt_trace_path", "btt_path_options", "btt_preview_course")),
            ("btt_hitboxes", FRESH),
            ("btt_run_settings", ("btt_start_save", "btt_hit_streak", "practice_cpu")),
        ]:
            action(ctx, parent)
            menu = press(ctx, "tap-a1", go_menu(ctx))
            snap(ctx, cue, proof, parent)
            proof[parent + "-rows"], menu = walk_menu(ctx, menu, expected)
            returned = press(ctx, "tap-b1", menu)
            if returned.values.get("action") != parent:
                raise RuntimeError(f"B did not return to {parent}: {returned.values}")
        action(ctx, "btt_layouts")
        routes.play(ctx, "tap-a1")
        opened = state(ctx, "tr.menu", {"editor": "Layouts", "open": "1"})
        snap(ctx, cue, proof, "saved-layouts")
        time.sleep(.6)
        routes.play(ctx, "tap-b1")
        state(ctx, "tr.menu", {"action": "btt_layouts", "open": "1"})
        proof["layouts"] = opened
    return routes._save(ctx, "groups-bridge-and-pace", proof)


def trace_timeline(ctx):
    """Wait for the first green timeline cell from the trace HUD before sending B."""
    from PIL import Image

    deadline = time.monotonic() + 4
    attempt = 0
    while time.monotonic() < deadline:
        still = ctx.shot(f"trace-timeline-{attempt}")
        with Image.open(still) as image:
            rgb = image.convert("RGB")
            width, height = rgb.size
            # The flown published trace uses the same timeline layout and colour.
            x, y = round(201 * width / 1920), round(873 * height / 1080)
            r, g, b = rgb.getpixel((x, y))
            if g >= 135 and g > r + 65 and g > b + 46:
                return str(still)
        attempt += 1
        time.sleep(.2)
    raise RuntimeError("The native Trace timeline did not reach frame one")


def trace(ctx):
    proof = {}
    action(ctx, "btt_hitboxes", "btt_record_trace")
    with film.take(ctx, "hitboxes-recorded", cap=95, stop_after_body=True, backend="native", fps=60) as cue:
        snap(ctx, cue, proof, "record-trace")
        routes.play(ctx, "tap-a1")
        io = routes.BridgePickerIO(ctx)
        deadline = time.monotonic() + 8
        native = routes._wait_tr_menu(io, deadline, opened=False)
        routes._wait_training_owner(io, native, deadline, "native")
        ctx.play("record-start")
        ctx.play("attack-jab")
        ctx.play("record-stop")
        proof["recorded-still"] = trace_timeline(ctx)
        snap(ctx, cue, proof, "trace-take")
        routes.play(ctx, "tap-b1")
        state(ctx, "tr.menu", {"open": "1"})
        action(ctx, "btt_hitboxes", "btt_record_trace")
        snap(ctx, cue, proof, "six-hitboxes-rows")
        proof["rows"], _ = walk_menu(ctx, go_menu(ctx), RECORDED)
    return routes._save(ctx, "trace-bridge-and-pace", proof)


def race(ctx):
    proof = {}
    # Begin at the idle menu, including when rerunning after a race.
    action(ctx, "start.2")
    before, _ = ctx.runner._state_block(ctx.on, "tr.practice", 6, lambda block: (
        not block["filtered"] and block["values"].get("game") in ("none", "btt"),
        str(block["values"]),
    ), ask_every=.1)
    if before["values"]["game"] == "btt":
        press(ctx, "tap-a1", go_menu(ctx))
        state(ctx, "tr.practice", {"game": "none", "phase": "idle"})
    with film.take(ctx, "preview-and-run", cap=110, stop_after_body=True, backend="native", fps=60) as cue:
        action(ctx, "btt_paths", "btt_preview_course")
        snap(ctx, cue, proof, "preview-course-row")
        routes.play(ctx, "tap-a1")
        placed = {"game": "btt", "phase": "placing", "wizard.step": "targets"}
        state(ctx, "tr.practice", placed)
        snap(ctx, cue, proof, "preview-placard")
        ctx.shot("preview-course-placement")
        time.sleep(1.2)
        routes.play(ctx, "tap-b1")
        count = int(state(ctx, "tr.practice", placed)["target.count"])
        if count == 0:
            routes.play(ctx, "tap-a1")
            state(ctx, "tr.practice", placed | {"target.count": "1"})
        # Stop the placing session and start again from the game's first row. The existing target
        # remains on this stage, so the Start row leads to Ready and then native attack starts time.
        action(ctx, "start.2")
        menu = press(ctx, "tap-a1", go_menu(ctx))
        state(ctx, "tr.practice", {"game": "none", "phase": "idle"})
        if menu.values.get("action") != "start.2":
            raise RuntimeError(f"Stop displaced Start: {menu.values}")
        snap(ctx, cue, proof, "start-race-from-group")
        routes.play(ctx, "tap-a1")
        state(ctx, "tr.practice", {"game": "btt", "phase": "ready"})
        snap(ctx, cue, proof, "ready")
        time.sleep(.8)
        ctx.play("attack-jab")
        proof["running"] = state(ctx, "tr.practice", {"game": "btt", "phase": "live"})
        snap(ctx, cue, proof, "running")
        ctx.shot("race-running")
    return routes._save(ctx, "race-bridge-and-pace", proof)
