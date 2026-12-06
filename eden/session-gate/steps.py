"""Session Gate evidence, driven only through the owned Eden runner."""
import hashlib
import json
import math
import os
import re
import struct
import sys
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from threading import Event
from pathlib import Path

import film
import native_picker
import routes

sys.path.insert(0, str(Path(__file__).resolve().parent))
import climbers_trace
import practice_observation


ROOT = "user/sdmc/ultimate/TrainingRooms"
DATA = ("macros", "saves", "combos", "sequences")
INDEX = "recording-index.json"
PLACEMENT = re.compile(r"hub_run cause=SaveStateLoad|state placed entry=|state costume")
RECAPTURE = {"recording.capture.role": "", "playback.indicator": ""}
RECORD_SETTINGS = {"lra_reset": [1, 0], "recording_crop": [0, 0, 0, 1],
                   "playback_indicator": [1, 0]}


def save(ctx, name, data):
    return routes._save(ctx, name, data)


def profile(ctx):
    """Restrict all direct host reads to the claimed run's writable SD."""
    run = Path(ctx.runner.out).resolve().parent
    path = Path(ctx.instance["profile"]).resolve()
    claim = json.loads((run / "state/lifecycle.json").read_bytes())
    config = json.loads((run / "config.json").read_bytes())
    if (not path.is_relative_to(run / "work") or not claim.get("claimed")
            or claim.get("released") or not claim.get("token") or len(config["instances"]) != 1
            or not config.get("card_lineup", {}).get("staged")):
        raise RuntimeError("An owned, private, single-seat full-card Eden profile is required")
    return path


def inventory(ctx):
    root = profile(ctx) / ROOT
    paths = [root / INDEX, root / "save_states.json"]
    for directory in DATA:
        paths.extend(sorted((root / directory).rglob("*")))
    result = {}
    for path in paths:
        if path.is_symlink() or not path.resolve().is_relative_to(root):
            raise RuntimeError(f"Refusing external recording evidence at {path.name}")
        if path.is_file():
            with path.open("rb") as stream:
                result[path.relative_to(root).as_posix()] = hashlib.file_digest(stream, "sha256").hexdigest()
    return result


def unchanged(ctx, baseline, label):
    final = inventory(ctx)
    save(ctx, label + "-files", {"before": baseline, "after": final})
    if baseline != final:
        changes = sorted(key for key in baseline.keys() | final.keys()
                         if baseline.get(key) != final.get(key))
        raise RuntimeError(f"{label}: recording or save files changed: {changes}")
    return final


def observe(ctx, provider, expected, *, after=None, cap=8):
    io = routes.BridgePickerIO(ctx)
    deadline = time.monotonic() + cap
    try:
        while True:
            ctx.check_stop()
            if provider in practice_observation.PROVIDERS:
                data = practice_observation.observe(io, provider, max(.01, deadline - time.monotonic()), after)
            else:
                data = native_picker.wait_sample(io, provider, deadline, after)
            if all(data.values.get(name) == value for name, value in expected.items()):
                return data
            if time.monotonic() >= deadline:
                raise RuntimeError(f"{provider} expected {expected}; observed {data.values}")
            after = data
    finally:
        io.cursor.close()


def menu(ctx, **fields):
    return observe(ctx, "tr.menu", fields)


def ui(ctx, **fields):
    return observe(ctx, "ssbu.ui", {"observation.active": "yes", **fields})


def same_boot(first, last):
    if first.clock[0] != last.clock[0]:
        raise RuntimeError("Bridge boot changed between evidence samples")


def sample(data):
    return {"clock": data.clock, "values": data.values}


def save_log_offset(ctx):
    log = profile(ctx) / ROOT / "practice-diagnostics.log"
    st = log.stat()
    return log, st.st_ino, st.st_size


def new_log(offset):
    path, inode, start = offset
    previous = path.with_name("practice-diagnostics.previous.log")
    for _ in range(3):
        try:
            with path.open("rb") as current:
                observed = os.fstat(current.fileno())
                if observed.st_ino == inode:
                    if observed.st_size < start:
                        raise RuntimeError("Diagnostic log was truncated after the recorded offset")
                    current.seek(start)
                    interval = current.read()
                    if path.stat().st_ino == inode:
                        return interval.decode("utf-8", errors="replace").splitlines()
                    continue
                with previous.open("rb") as earlier:
                    predecessor = os.fstat(earlier.fileno())
                    if predecessor.st_ino != inode or predecessor.st_size < start:
                        break
                    earlier.seek(start)
                    interval = earlier.read() + current.read()
                    if path.stat().st_ino == observed.st_ino and previous.stat().st_ino == inode:
                        return interval.decode("utf-8", errors="replace").splitlines()
        except FileNotFoundError:
            time.sleep(.04)
    raise RuntimeError("Diagnostic generations no longer contain the complete observed interval")



def install_guard(ctx, *, waiting=False, trace_only=False):
    active_profile = profile(ctx)
    config = json.loads((Path(ctx.runner.out).parent / "config.json").read_bytes())
    expected = {item["name"]: item["sha256"] for item in config["instances"][0]["plugins"]}
    folder = active_profile / "user/sdmc/atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
    actual = {}
    for path in sorted(folder.rglob("*.nro")):
        with path.open("rb") as stream:
            actual[path.relative_to(folder).as_posix()] = hashlib.file_digest(stream, "sha256").hexdigest()
    required = {"libtraining_rooms.nro", "libssbu_hw_bridge.nro", "libssbu_tile_cursor.nro"}
    if not required <= actual.keys() or expected != actual:
        raise RuntimeError("Mounted plugin hashes do not match the claimed full lineup")
    pinned = ctx.runner.plan.get("target", {}).get("plugin", {}).get("nro_sha256")
    if not pinned or pinned != actual["libtraining_rooms.nro"]:
        raise RuntimeError("The running setup must pin the exact installed Session Gate NRO")
    routes.configure_boot(ctx, volume=0, gdb_port=None if trace_only else ctx.instance.get("gdb_port"))
    if waiting:
        interface = config.get("network_interface")
        if not interface or interface == "lo":
            raise RuntimeError("Set the booked local non-loopback interface explicitly")
        routes.host_network(ctx, interface=interface, room=True, lan_online=False, ldn_mitm=True)
        ctx.call("settings.save", {})
    volume = ctx.call("settings.get", {"key": "core.volume"}).get("value")
    if str(volume) != "0":
        raise RuntimeError("Eden volume is not muted at load admission")
    return save(ctx, "muted-preload", {"volume": 0, "local_wireless": waiting, "plugins": actual})


def start_title(ctx):
    routes.load_game(ctx, gdb_port=ctx.instance.get("gdb_port"), min_fps=1, cap=420)
    routes.bridge_on(ctx)
    routes.bridge_alive(ctx)
    return routes.to_main(ctx)


def setup_training(ctx, *, waiting=False):
    offset = save_log_offset(ctx) if not waiting else None
    routes.reach_training(ctx, p1="Mario", cpu="Mario", stage="Battlefield", cap=240)
    values = dict(RECORD_SETTINGS)
    if waiting:
        values["lobby_practice"] = [1, 0]
    else:
        native = routes.native_state(ctx, fresh=("scene",))["scene"]
        if native["class"] != "training":
            raise RuntimeError("The original-value baseline is outside native Training")
        save(ctx, "native-baseline", first_values(new_log(offset), native))
        values["stage_hazards"] = [0, 1]
    routes.tr_settings(ctx, values=values)
    routes.tr_close(ctx)
    return sample(menu(ctx, scene="training", open="0", **RECAPTURE))


def start_take(ctx, role, scene):
    before = menu(ctx, scene=scene, open="0", **RECAPTURE)
    ctx.play("record-popup")
    opened = menu(ctx, scene=scene, **{"recording.popup.open": "1"})
    same_boot(before, opened)
    if opened.values.get("recording.popup.role") != role:
        ctx.press("zr", 100)
        opened = menu(ctx, scene=scene, **{"recording.popup.open": "1", "recording.popup.role": role})
        same_boot(before, opened)
    ctx.press("b", 88)
    menu(ctx, scene=scene, **{"recording.popup.open": "0", "recording.popup.role": role})
    ctx.play("record-" + role, among=("record-cpu", "record-player"))
    active = menu(ctx, scene=scene, **{"recording.capture.role": role})
    same_boot(before, active)
    return active


def recording_reset(ctx, scene, role, label):
    baseline = inventory(ctx)
    entries = (0, 1) if scene == "training" else (0, 4)
    log = save_log_offset(ctx)
    home = routes.fenced_positions(ctx, entries=entries)
    film.fullscreen(ctx)
    with film.take(ctx, label, cap=75, stop_after_body=True, backend="native") as cue:
        active = start_take(ctx, role, scene)
        ctx.stick(.75, 0, ms=270)
        moved = routes.fenced_positions(ctx, entries=entries)
        actor = 0 if role == "player" else 1
        original = home["positions"][actor]
        displaced = moved["positions"][actor]
        if abs(float(original["x"]) - float(displaced["x"])) < 2:
            raise RuntimeError("The active recording never moved the sampled actor")
        cue("active-before-reset")
        ctx.shot(label + "-active")
        routes.play(ctx, "reset-lra")
        inactive = observe(ctx, "tr.menu", {"scene": scene, **RECAPTURE}, after=active)
        restored = routes.fenced_positions(ctx, entries=entries)
        final = restored["positions"][actor]
        if not all(math.isclose(float(final[axis]), float(original[axis]), abs_tol=2.0) for axis in ("x", "y")):
            raise RuntimeError("The reset did not return the recorded actor to the sampled start pose")
        cue("discarded-reset")
        ctx.shot(label + "-discarded")
        reopened = read_library(ctx, scene, inactive)
    logs = new_log(log)
    pattern = r"hub_run cause=TrainingReset" if scene == "training" else r"state placed entry="
    if not any(re.search(pattern, line) for line in logs):
        raise RuntimeError("The diagnostic log lacks the appropriate accepted reset marker")
    return save(ctx, label, {"active": sample(active), "inactive": sample(inactive), "library": reopened,
                            "home": home, "moved": moved, "restored": restored, "log": logs,
                            "files": unchanged(ctx, baseline, label)})


def read_library(ctx, scene, previous):
    ctx.play("record-popup")
    opened = menu(ctx, scene=scene, **{"recording.popup.open": "1", **RECAPTURE})
    ctx.shot("library-after-discard")
    ctx.press("b", 88)
    closed = menu(ctx, scene=scene, **{"recording.popup.open": "0", **RECAPTURE})
    same_boot(previous, opened)
    same_boot(previous, closed)
    return sample(opened)


def quit_and_return(ctx):
    baseline = inventory(ctx)
    log = save_log_offset(ctx)
    film.fullscreen(ctx)
    with film.take(ctx, "training-quit-and-reentry", cap=170, stop_after_body=True, backend="native") as cue:
        active = start_take(ctx, "cpu", "training")
        ctx.stick(.65, 0, ms=220)
        cue("active-before-quit")
        ctx.shot("active-before-quit")
        quit_receipt = routes.quit_training(ctx)
        if quit_receipt["boot"] != active.clock[0]:
            raise RuntimeError("Quit Training receipt belongs to another boot")
        cue("native-training-css")
        ctx.shot("native-training-css")
        # Offset is before the fresh native stage load, after the initial visit ended.
        _, hazard_inode, hazard_start = save_log_offset(ctx)
        routes.reach_training(ctx, p1="Mario", cpu="Kazuya", stage="Battlefield", cap=100)
        hazard_lines = new_log((log[0], hazard_inode, hazard_start))
        borrow = [matched[0] for line in hazard_lines if (matched := HAZARD_LOAN.search(line))
                  and matched[1] == "borrow" and matched[3] == "0"]
        if not borrow:
            raise RuntimeError("The fresh native Training load did not loan the Hazards Off byte")
        save(ctx, "hazards-off-load", {"boot": active.clock[0], "borrow": borrow[-1]})
        inactive = menu(ctx, scene="training", **RECAPTURE)
        same_boot(active, inactive)
        cue("reentry-is-idle")
        reopened = read_library(ctx, "training", inactive)
        ctx.shot("reentry-is-idle")
    return save(ctx, "training-quit-and-reentry", {"active": sample(active), "quit": quit_receipt,
                "reentry": sample(inactive), "library": reopened, "log": new_log(log),
                "files": unchanged(ctx, baseline, "training-quit")})


def climbers_roster(ctx, *, leader=1, partner=True, newer_than=0):
    other = 1 - leader
    def qualifies(state):
        roster, frames = state.get("roster", {}), state.get("roster_frames", {})
        return (state.get("scene", {}).get("class") == "training"
                and roster.get(other) == {"kind": 0, "nana": False}
                and roster.get(leader) == {"kind": 75, "nana": partner}
                and frames.get(leader, 0) > newer_than)
    state = routes.wait_native(ctx, qualifies, fresh=("scene", "roster"), roster_entries=(0, 1), cap=8)
    return {"scene": state["scene"], "roster": state["roster"], "roster_frames": state["roster_frames"]}


def climbers_native_sample(ctx, leader=1):
    state = routes.native_state(ctx, fresh=("scene", "fighters"), cap=4)
    fighters = state.get("fighters", {})
    if (state.get("scene", {}).get("class") != "training" or set(fighters) != {0, 1}
            or (fighters[leader]["kind"], fighters[1 - leader]["kind"]) != (75, 0)
            or fighters[0].get("frame") != fighters[1].get("frame")):
        raise RuntimeError("Sample is outside the current native Mario versus Ice Climbers Training pair")
    return {"scene": state["scene"], "fighters": fighters}


def climbers_fixed_action(ctx, leader):
    done, ready = Event(), Event()
    frames = []
    def collect():
        try:
            frames.append(climbers_native_sample(ctx, leader))
        finally:
            ready.set()
        while not done.is_set():
            frames.append(climbers_native_sample(ctx, leader))
            done.wait(.04)
    with ThreadPoolExecutor(max_workers=1) as pool:
        observer = pool.submit(collect)
        try:
            if not ready.wait(5):
                raise RuntimeError("No native Training frame before the verified pad segment")
            if observer.done():
                observer.result()
            ctx.play("ice-climbers-probe")
        finally:
            done.set()
            observer.result()
    return frames


def climbers_human(ctx):
    routes.set_cpu(ctx, "Mario", cap=55)
    routes.set_player(ctx, "Ice Climbers", cap=55)
    routes.tr_close(ctx)
    ready = menu(ctx, scene="training", open="0", **RECAPTURE)
    roster = climbers_roster(ctx, leader=0)
    offset = save_log_offset(ctx)
    film.fullscreen(ctx)
    with film.take(ctx, "s09-human-ice-climbers-baseline", cap=45, stop_after_body=True, backend="native") as cue:
        cue("human-partner-present")
        ctx.shot("s09-human-pair")
        cue("human-fixed-pad-input")
        samples = climbers_fixed_action(ctx, 0)
        same_boot(ready, menu(ctx, scene="training", open="0", **RECAPTURE))
        cue("human-fixed-pad-ended")
    result = {"boot": ready.clock[0], "roster": roster, "native": samples, "raw_diagnostics": new_log(offset),
              "leader_jab": leader_jab(samples, leader=0), "film_review": "pending"}
    save(ctx, "s09-human-baseline", result)
    result["timing"] = climbers_trace.measured_phase(climbers_trace.parse_phase(result["raw_diagnostics"], "human", 0))
    result["paired_edges"] = climbers_trace.assert_fixed_phase(result["timing"])
    save(ctx, "s09-human-baseline", result)
    if not result["leader_jab"]:
        raise RuntimeError("The human Ice Climbers did not produce a native grounded jab")
    return result


def climbers_library(ctx, old, old_active, *, role="cpu"):
    other = "player" if role == "cpu" else "cpu"
    root = profile(ctx) / ROOT
    cutoff = time.monotonic() + 10
    while time.monotonic() < cutoff:
        current = inventory(ctx)
        index_path = root / INDEX
        after = json.loads(index_path.read_bytes())["active"] if index_path.is_file() else {}
        key = after.get(role)
        if isinstance(key, str) and re.fullmatch(r"macro-[0-9]+", key) and key != old_active.get(role):
            recording = f"macros/{key}.json"
            path = root / recording
            if recording in current and recording not in old and path.is_file():
                data = json.loads(path.read_bytes())
                break
        ctx.check_stop()
        time.sleep(.10)
    else:
        raise RuntimeError("The recorded Ice Climbers take never became the active new saved recording")
    words = [int(frame["buttons"]) for frame in data["frames"]]
    edges = sum(bool(word & 1) and (previous & 1) == 0 for previous, word in zip([0] + words, words))
    if after.get(other) != old_active.get(other) or data["start"]["fighter_kind"] != 75 or edges != 3:
        raise RuntimeError("The active Ice Climbers take must contain exactly three native attack presses for Ice Climbers")
    mapped = [{field: int(frame[field]) for field in ("buttons", "lstick_x", "lstick_y", "rstick_x", "rstick_y")}
              for frame in data["frames"]]
    with_stick = any(frame["lstick_x"] < 0 for frame in mapped)
    if not with_stick or any(frame["lstick_y"] or frame["rstick_x"] or frame["rstick_y"] for frame in mapped):
        raise RuntimeError("The take lacks its single-axis fixed pad motion")
    return key, {"active": after, "file": recording, "sha256": current[recording],
                 "attack_edges": edges, "frame_count": len(words), "mapped_frames": mapped}


def leader_jab(frames, leader=1):
    return any(frame["fighters"][1 - leader]["status"] == 0 and frame["fighters"][leader]["status"] == 39
               for frame in frames)


def climbers_playback(ctx, stopped, role, leader, persisted, cue):
    cue("s09-playback-request")
    playback_start = time.monotonic()
    ctx.play("play-" + role, among=("play-cpu", "play-player"))
    playback = observe(ctx, "tr.menu", {"scene": "training", "recording.capture.role": "",
                                          "playback.indicator": role}, after=stopped, cap=4)
    same_boot(stopped, playback)
    cue("s09-native-playback")
    until = playback_start + min(8, max(4, persisted["frame_count"] / 25))
    frames = []
    current = playback
    while time.monotonic() < until:
        ctx.check_stop()
        frames.append(climbers_native_sample(ctx, leader))
        if len(frames) > 2:
            current = menu(ctx, scene="training")
            if current.values["playback.indicator"] == "":
                break
        time.sleep(.04)
    if current.values["playback.indicator"] == role:
        ctx.play("play-" + role, among=("play-cpu", "play-player"))
    finished = menu(ctx, scene="training", **RECAPTURE)
    same_boot(playback, finished)
    cue("s09-playback-ended")
    return playback, finished, frames


def climbers_timing(diagnostics, role, leader, control):
    timing = {}
    for phase, lines in diagnostics.items():
        probe = climbers_trace.parse_phase(lines, f"{role}-{phase}", leader)
        measured = climbers_trace.measured_phase(probe)
        delay = climbers_trace.assert_fixed_phase(measured, control["timing"])
        timing[phase] = {"measured": measured, "delay": delay}
    return timing


def climbers_player_record_play(ctx):
    old = inventory(ctx)
    index = profile(ctx) / ROOT / INDEX
    old_active = json.loads(index.read_bytes()).get("active", {}) if index.is_file() else {}
    ready = menu(ctx, scene="training", open="0", **RECAPTURE)
    human = json.loads((Path(ctx.runner.out) / "ice-climbers-human/s09-human-baseline.json").read_bytes())
    if human["boot"] != ready.clock[0] or "timing" not in human:
        raise RuntimeError("P1 record/play requires the paired human baseline on this boot")
    roster = climbers_roster(ctx, leader=0)
    offset = save_log_offset(ctx)
    film.fullscreen(ctx)
    with film.take(ctx, "s09-p1-ice-climbers-record-and-play", cap=85, stop_after_body=True, backend="native") as cue:
        capture = start_take(ctx, "player", "training")
        same_boot(ready, capture)
        cue("s09-native-p1-capture")
        record = climbers_fixed_action(ctx, 0)
        ctx.play("record-player")
        recording_log = new_log(offset)
        stopped = observe(ctx, "tr.menu", {"scene": "training", **RECAPTURE}, after=capture, cap=6)
        key, persisted = climbers_library(ctx, old, old_active, role="player")
        playback_offset = save_log_offset(ctx)
        playback, finished, played = climbers_playback(ctx, stopped, "player", 0, persisted, cue)
    new = inventory(ctx)
    if new.get(persisted["file"]) != persisted["sha256"]:
        raise RuntimeError("The selected P1 recording changed during playback")
    log = new_log(playback_offset)
    receipt = {"boot": ready.clock[0], "roster": roster, "take": key, "persisted": persisted,
               "capture": sample(capture), "playback": sample(playback), "finished": sample(finished),
               "record": record, "play": played, "phase_diagnostics": {"record": recording_log, "play": log},
               "leader_jab": {"record": leader_jab(record, leader=0), "play": leader_jab(played, leader=0)}}
    save(ctx, "s09-p1-record-play", receipt)
    receipt["timing"] = climbers_timing(receipt["phase_diagnostics"], "p1", 0, human)
    save(ctx, "s09-p1-record-play", receipt)
    if not all(receipt["leader_jab"].values()):
        raise RuntimeError("No native P1 jab with idle CPU during the P1 take and playback")
    return receipt


def climbers_record_play(ctx):
    baseline = inventory(ctx)
    index = profile(ctx) / ROOT / INDEX
    old_active = json.loads(index.read_bytes()).get("active", {}) if index.is_file() else {}
    routes.set_player(ctx, "Mario", cap=55)
    routes.set_cpu(ctx, "Ice Climbers", cap=55)
    routes.tr_close(ctx)
    ready = menu(ctx, scene="training", open="0", **RECAPTURE)
    human = json.loads((Path(ctx.runner.out) / "ice-climbers-human/s09-human-baseline.json").read_bytes())
    if human["boot"] != ready.clock[0] or "timing" not in human:
        raise RuntimeError("CPU record/play requires the paired human baseline on this boot")
    roster = climbers_roster(ctx)
    offset = save_log_offset(ctx)
    native = {"record": [], "play": []}
    film.fullscreen(ctx)
    with film.take(ctx, "s09-ice-climbers-cpu-record-and-play", cap=94, stop_after_body=True, backend="native") as cue:
        cue("ice-climbers-partner-present")
        ctx.shot("s09-ice-climbers-pair")
        capture = start_take(ctx, "cpu", "training")
        same_boot(ready, capture)
        routes.frame_advancing(ctx, frames=36, cap=5)
        cue("s09-cpu-records-fixed-pad-input")
        native["record"] = climbers_fixed_action(ctx, 1)
        ctx.play("record-cpu")
        recording_log = new_log(offset)
        stopped = observe(ctx, "tr.menu", {"scene": "training", **RECAPTURE}, after=capture, cap=6)
        same_boot(capture, stopped)
        cue("s09-record-saved")
        key, persisted = climbers_library(ctx, baseline, old_active)
        pair = climbers_roster(ctx, newer_than=roster["roster_frames"][1])
        playback_offset = save_log_offset(ctx)
        playback, finished, native["play"] = climbers_playback(ctx, stopped, "cpu", 1, persisted, cue)
    log = new_log(playback_offset)
    after = inventory(ctx)
    if after.get(persisted["file"]) != persisted["sha256"]:
        raise RuntimeError("The selected CPU recording changed during playback")
    record = {"boot": ready.clock[0], "human_baseline": "ice-climbers-human/s09-human-baseline.json",
              "roster": roster, "roster_before_play": pair, "take": key,
              "persisted": persisted, "capture": sample(capture), "stopped": sample(stopped),
              "playback": sample(playback), "finished": sample(finished), "native": native,
              "leader_jab": {phase: leader_jab(frames) for phase, frames in native.items()},
              "phase_diagnostics": {"record": recording_log, "play": log}, "partner_film_review": "pending"}
    save(ctx, "s09-ice-climbers-proof", record)
    record["timing"] = climbers_timing(record["phase_diagnostics"], "cpu", 1, human)
    save(ctx, "s09-ice-climbers-proof", record)
    if not all(record["leader_jab"].values()):
        raise RuntimeError("No native CPU leader jab with idle P1 during recording and playback")
    return record


def climbers_jab_spacing(ctx):
    def bodies():
        return climbers_native_sample(ctx)["fighters"]

    routes.play(ctx, "reset-lra")
    current = bodies()
    if abs(current[1]["x"] - current[0]["x"]) > 17:
        direction = 1 if current[0]["x"] < current[1]["x"] else -1
        ctx.stick(direction, 0, ms=610)
        time.sleep(.20)
        current = bodies()
    jumped = False
    for _ in range(9):
        p1, cpu = current[0], current[1]
        dx, rise = cpu["x"] - p1["x"], cpu["y"] - p1["y"]
        if p1["situation"] != 0 or cpu["situation"] != 0 or not (abs(rise) < 2 or 16 < rise < 30):
            raise RuntimeError("The reaction approach lost qualified Training geometry")
        if not jumped and 3 < abs(dx) < 15 and 16 < rise < 30:
            jumped = True
            ctx.press("r", 145)
            time.sleep(.90)
        elif abs(abs(dx) - 10) <= 2 and abs(rise) < 2 and p1["lr"] * dx > 0:
            return {"fighters": current, "gap": abs(dx)}
        else:
            error = abs(dx) - 10
            direction = 1 if dx >= 0 else -1
            x = direction * (.55 if error >= -2 else -.45)
            ctx.stick(x, 0, ms=min(240, max(65, int(abs(error) * 11))))
            time.sleep(.20)
        current = bodies()
    raise RuntimeError("The CPU did not reach a same-floor forward-jab distance")


def climbers_reaction(ctx):
    keys = ("mash_state", "mash_triggers", "follow_up", "aerial_drift")
    old = json.loads(routes._fetch_settings(ctx))["menu"]
    fields = {key: list(old[key]) for key in keys}
    if [len(fields[key]) for key in keys] != [30, 17, 30, 5]:
        raise RuntimeError("Unexpected CPU settings width for the fixed Forward Air / In fixture")
    controls = {"mash_state": [int(i == 7) for i in range(30)],
                "mash_triggers": [int(i == 0) for i in range(17)], "follow_up": [0] * 30}
    ready = menu(ctx, scene="training", open="0", **RECAPTURE)
    roster = climbers_roster(ctx)
    outcome = {"roster": roster, "boot": ready.clock[0], "settings": controls, "trials": {}}
    film.fullscreen(ctx)
    try:
        with film.take(ctx, "s09-aerial-drift-reaction", cap=165, stop_after_body=True, backend="native") as cue:
            for label, drift in (("control", [0] * 5), ("in", [0, 1, 0, 0, 0])):
                routes.tr_settings(ctx, values={**controls, "aerial_drift": drift})
                routes.tr_close(ctx)
                offset = save_log_offset(ctx)
                start = climbers_jab_spacing(ctx)
                cue("s09-drift-" + label)
                ctx.press("a", 60)
                samples = []
                deadline = time.monotonic() + 3
                while time.monotonic() < deadline:
                    samples.append(climbers_native_sample(ctx))
                    time.sleep(.04)
                outcome["trials"][label] = {"option": drift, "spacing": start, "native": samples,
                                             "raw_diagnostics": new_log(offset)}
                same_boot(ready, menu(ctx, scene="training", **RECAPTURE))
    finally:
        routes.tr_settings(ctx, values=fields)
        routes.tr_close(ctx)
        save(ctx, "s09-aerial-drift-proof", outcome)
    for trial in outcome["trials"].values():
        actual = trial["native"]
        if (not any(frame["fighters"][1]["dmg"] > trial["spacing"]["fighters"][1]["dmg"] for frame in actual)
                or not any(frame["fighters"][1]["status"] == 54 for frame in actual)):
            raise RuntimeError("The real jab must hit CPU Ice Climbers before its Forward Air")
    control, inward = (outcome["trials"][name] for name in ("control", "in"))
    fighters = inward["spacing"]["fighters"]
    sign = 1 if fighters[0]["x"] > fighters[1]["x"] else -1
    outcome["direction_probe"] = climbers_trace.assert_aerial_drift(control["raw_diagnostics"],
                                                                  inward["raw_diagnostics"], sign)
    return save(ctx, "s09-aerial-drift-proof", outcome)


def climbers_mapped_bytes(frames):
    fields = ("buttons", "lstick_x", "lstick_y", "rstick_x", "rstick_y")
    encoded = [struct.pack("<Ibbbb", *(frame[field] for field in fields)) for frame in frames]
    neutral = bytes(8)
    head = next(index for index, frame in enumerate(encoded) if frame != neutral)
    tail = len(encoded) - next(index for index, frame in enumerate(reversed(encoded)) if frame != neutral)
    return b"".join(encoded[head:tail])


def climbers_solo(ctx):
    old = inventory(ctx)
    index = profile(ctx) / ROOT / INDEX
    active = json.loads(index.read_bytes()).get("active", {})
    paired = json.loads((Path(ctx.runner.out) / "ice-climbers-record-play/s09-ice-climbers-proof.json").read_bytes())
    routes.tr_settings(ctx, values={"solo_popo_cpu": [1, 0]})
    routes.tr_close(ctx)
    routes.set_cpu(ctx, "Link", cap=55)
    routes.set_cpu(ctx, "Ice Climbers", cap=55)
    routes.tr_close(ctx)
    ready = menu(ctx, scene="training", open="0", **RECAPTURE)
    if paired["boot"] != ready.clock[0]:
        raise RuntimeError("The partner absence must be on the same boot as the paired runs")
    roster = climbers_roster(ctx, partner=False)
    offset = save_log_offset(ctx)
    film.fullscreen(ctx)
    with film.take(ctx, "s09-solo-popo-fixed-take", cap=52, stop_after_body=True, backend="native") as cue:
        cue("s09-native-partner-absent")
        ctx.shot("s09-solo-popo")
        capture = start_take(ctx, "cpu", "training")
        same_boot(ready, capture)
        routes.frame_advancing(ctx, frames=36, cap=5)
        cue("s09-solo-fixed-pad-input")
        samples = climbers_fixed_action(ctx, 1)
        ctx.play("record-cpu")
        finished = menu(ctx, scene="training", **RECAPTURE)
        same_boot(capture, finished)
        _, solo = climbers_library(ctx, old, active)
        cue("s09-solo-take-committed")
    final_roster = climbers_roster(ctx, partner=False, newer_than=roster["roster_frames"][1])
    paired_bytes = climbers_mapped_bytes(paired["persisted"]["mapped_frames"])
    solo_bytes = climbers_mapped_bytes(solo["mapped_frames"])
    receipt = {"boot": ready.clock[0], "roster": roster, "final_roster": final_roster, "capture": sample(capture),
               "finish": sample(finished), "native": samples, "solo": solo, "raw_diagnostics": new_log(offset),
               "paired_take": paired["persisted"]["sha256"], "leader_jab": leader_jab(samples),
               "mapped_core": {"bytes_equal": paired_bytes == solo_bytes,
                               "paired_sha256": hashlib.sha256(paired_bytes).hexdigest(),
                               "solo_sha256": hashlib.sha256(solo_bytes).hexdigest(),
                               "paired_bytes": len(paired_bytes), "solo_bytes": len(solo_bytes)}}
    save(ctx, "s09-solo-proof", receipt)
    if not receipt["leader_jab"]:
        raise RuntimeError("The solo leader did not execute a native jab")
    observations = climbers_trace.parse_phase(receipt["raw_diagnostics"], "cpu-record", 1)
    absent = [row["frame"] for row in observations if row["partner_link"] == "absent"
              and (climbers_trace.sign_x(row["leader"]) or climbers_trace.attack(row["leader"]))]
    if not absent or any(row["partner"] is not None for row in observations):
        raise RuntimeError("The active solo take lacks a positive native no-partner observation")
    receipt["active_absence_frames"] = absent
    return save(ctx, "s09-solo-proof", receipt)



def open_waiting(ctx):
    routes.back_to_main(ctx)
    routes.to_main(ctx)
    route = routes.wireless_room(ctx, ready_cap=90, fighter="Mario")
    waiting = solo_room(ctx)
    return save(ctx, "solo-waiting", {"route": route, "owner": sample(waiting)})


def solo_room(ctx):
    return ui(ctx, screen="ldn.waiting", **{"ldn.role": "host", "ldn.net.nodes": "1/8",
                                           "ldn.request_pending": "no", "room.go": "no"})


def end_waiting(ctx):
    before = solo_room(ctx)
    baseline = inventory(ctx)
    film.fullscreen(ctx)
    with film.take(ctx, "waiting-depart-and-reentry", cap=210, stop_after_body=True, backend="native") as cue:
        active = start_take(ctx, "player", "lobby")
        ctx.stick(.65, 0, ms=220)
        cue("active-solo-waiting")
        ctx.shot("active-solo-waiting")
        same_boot(before, solo_room(ctx))
        ctx.play("ldn-leave-stock")
        returned = observe(ctx, "ssbu.ui", {"observation.active": "yes", "screen": "ldn.room_list"},
                           after=before, cap=15)
        same_boot(before, returned)
        ctx.play("ldn-rooms-back")
        main = ui(ctx, screen="main_menu")
        same_boot(before, main)
        cue("native-main-after-close")
        ctx.shot("native-main-after-close")
        outside = menu(ctx, **RECAPTURE)
        same_boot(before, outside)
        if outside.values.get("scene") == "lobby":
            raise RuntimeError("No native waiting-room departure observed")
        routes.wireless_room(ctx, ready_cap=90, fighter="Mario")
        same_boot(before, solo_room(ctx))
        inactive = menu(ctx, scene="lobby", **RECAPTURE)
        same_boot(before, inactive)
        reopened = read_library(ctx, "lobby", inactive)
        cue("fresh-waiting-is-idle")
    return save(ctx, "waiting-depart-and-reentry", {"active": sample(active), "returned": sample(returned),
                "outside": sample(outside), "reentry": sample(inactive), "library": reopened,
                "files": unchanged(ctx, baseline, "waiting-depart")})


KO_SAVE_OPTIONS = {"save_state_enable": [1, 0], "save_state_autoload": [1, 0]}


def bound_ko_save(ctx):
    root = profile(ctx) / ROOT
    before = inventory(ctx)
    ident = json.loads((root / INDEX).read_bytes()).get("bound_save") if INDEX in before else None
    if not isinstance(ident, str) or not re.fullmatch(r"[a-z0-9_-]+", ident):
        return None
    relative = f"saves/{ident}.json"
    if relative not in before:
        return None
    saved = json.loads((root / relative).read_bytes())
    if not (saved.get("player") and saved.get("cpu")):
        return None
    return {"id": ident, "path": relative, "sha256": before[relative],
            "player": saved["player"], "cpu": saved["cpu"]}


def prepare_ko_save(ctx):
    prior = menu(ctx, scene="training", open="0", **RECAPTURE)
    routes.tr_settings(ctx, values=KO_SAVE_OPTIONS)
    routes.tr_close(ctx)
    offset = save_log_offset(ctx)
    accepted = routes.chord(ctx, "tr-save")
    deadline = time.monotonic() + 10
    bound = bound_ko_save(ctx)
    while bound is None and time.monotonic() < deadline:
        ctx.check_stop()
        time.sleep(.12)
        bound = bound_ko_save(ctx)
    if bound is None:
        raise RuntimeError("Native Save did not publish a hash-checked bound two-role file")
    scene = menu(ctx, scene="training", open="0", **RECAPTURE)
    same_boot(prior, scene)
    return save(ctx, "ko-native-save", {"boot": scene.clock[0], "ui": sample(scene), "bound": bound,
                                        "settings": KO_SAVE_OPTIONS, "save_chord": accepted, "log": new_log(offset)})


def prepare_ko(ctx):
    settings = {**KO_SAVE_OPTIONS, "shield_state": [0, 1, 0, 0],
                "game_speed": [int(i in (5, 8)) for i in range(16)], "stage_hazards": [0, 1]}
    scene = menu(ctx, scene="training", open="0", **RECAPTURE)
    outset = save_log_offset(ctx)
    controls = Path(ctx.runner.out)
    baseline = json.loads((controls / "training/native-baseline.json").read_bytes())
    load = json.loads((controls / "training-quit/hazards-off-load.json").read_bytes())
    binding = json.loads((controls / "ko-save/ko-native-save.json").read_bytes())
    if binding["boot"] != scene.clock[0] or bound_ko_save(ctx) != binding["bound"]:
        raise RuntimeError("Native overrides need the original hash-checked bound save from this boot")
    routes.tr_settings(ctx, values=settings)
    routes.tr_close(ctx)
    routes.waiting_speed_popup(ctx, "left", 2, lambda: ctx.shot("training-original-speed"),
                               lambda: ctx.shot("training-half-speed"))
    bridge_speed = routes.native_state(ctx, fresh=("scene", "speed"))
    active = new_log(outset)
    applied = [line for line in active if re.search(r"\[GameSpeed\] training write value=4 was=1(?:\b|$)", line)]
    infinite = [line for line in active if "shield_damage_mul write=0" in line]
    save(ctx, "active-native-overrides", {"training_speed": bridge_speed.get("speed"),
                                         "rate_writes": applied, "shield_writes": infinite})
    if not (applied and infinite):
        raise RuntimeError("Training did not witness both Infinite Shield and native 1/2 speed before exit")
    routes.back_to_main(ctx)
    main = ui(ctx, screen="main_menu")
    if main.clock[0] != load["boot"]:
        raise RuntimeError("Training StageLoad receipt belongs to another boot")
    closed_loan = (hazard_release_for(load["borrow"], new_log(outset)) if "borrow" in load
                   else hazard_loan(new_log((outset[0], load["inode"], load["start"]))))
    released_slot = slow_slot_release(new_log(outset))
    data = json.loads(routes._fetch_settings(ctx))
    observed = {key: data["menu"].get(key) for key in settings}
    if observed != settings:
        raise RuntimeError("Save States and Auto-load on death are not both still enabled")
    return save(ctx, "ko-fixture", {"settings": observed, "main": sample(main), "bound": binding["bound"]["path"],
                "binding": binding, "native_baseline": baseline,
                "training_hazard_events": closed_loan, "training_slow_slot": released_slot,
                "training_speed": bridge_speed.get("speed"),
                "files": inventory(ctx)})




STOCK_BUTTONS = frozenset(("left", "right", "up", "down", "a", "b", "plus"))
STOCK_STICKS = {"stick-left": (-.8, 0), "stick-right": (.8, 0), "stick-up": (0, .8), "stick-down": (0, -.8)}
ATTENDED_CSS_STICKS = {"css-left-long": (-1, 0, 440), "css-down-left": (-.95, -.23, 280)}
ATTENDED_RULE_STILLS = {"stock-two-stock", "stock-hazards-on"}
ATTENDED_MAX_INPUTS = 40
ATTENDED_ROUTE_SECONDS = 400
STOCK_SCREENS = ("main_menu", "rules", "stage_select", "css.smash")
STOCK_STILLS = {"stock-rules-hazards-on", "stock-smashville", "stock-cpu-ready"}
FIRST_NATIVE = re.compile(
    r"\[SessionGate\] first_fighter mode=(0x[0-9a-f]+) melee=(0x[0-9a-f]+)"
    r" shield_bits=(?:Some\((\d+)\)|None) rate_code=(?:Some\((\d+)\)|None)"
    r" update_rate=(?:Some\((\d+)\)|None) step_bits=(?:Some\((\d+)\)|None)"
    r" hazard=(?:Some\((\d+)\)|None)$"
)
SLOW_RELEASE = re.compile(
    r"\[SessionGate\] slow_slot event=release table=(0x[0-9a-f]+) slot=(\d+) held=(\d+) original=(\d+)$"
)
HAZARD_LOAN = re.compile(
    r"\[SessionGate\] stage_hazards event=(borrow|release) original=(\d+) applied=(\d+)"
    r"(?: current=(\d+))?$"
)
GUARD_BREAK_IDS = ("FIGHTER_STATUS_KIND_GUARD_BREAK_FLY", "FIGHTER_STATUS_KIND_GUARD_BREAK_FALL",
                   "FIGHTER_STATUS_KIND_GUARD_BREAK_DOWN")
NATIVE_VALUES = ("shield_bits", "rate_code", "update_rate", "step_bits", "hazard")


def validate_stock_route(plan):
    if not isinstance(plan, dict) or plan.get("schema") != 1 or not isinstance(plan.get("calibration"), str) \
            or not plan["calibration"].strip() or plan.get("guard") not in ("l", "r", "zl", "zr") \
            or plan.get("walk") not in (-1, 1):
        raise RuntimeError("Stock route needs a native calibration reference, an observed guard binding and a walk direction")
    plugin_hashes = plan.get("plugins")
    if (not isinstance(plugin_hashes, dict)
            or set(plugin_hashes) != {"libssbu_hw_bridge.nro", "libssbu_tile_cursor.nro"}
            or any(not isinstance(value, str) or not re.fullmatch(r"[0-9a-f]{64}", value)
                   for value in plugin_hashes.values())):
        raise RuntimeError("Stock route calibration must pin the native bridge and tile provider hashes")
    steps = plan.get("steps")
    if not isinstance(steps, list) or not 5 <= len(steps) <= 24:
        raise RuntimeError("Stock route needs 5–24 qualified real-pad steps")
    screens = []
    stills = set()
    for index, step in enumerate(steps):
        if not isinstance(step, dict) or not isinstance(step.get("ui"), dict):
            raise RuntimeError(f"Stock route step {index + 1} has no native gate")
        fields = step["ui"]
        screen = fields.get("screen")
        optional_capture = step.get("capture")
        real_pad = step.get("press") in STOCK_BUTTONS or (
            screen in ("stage_select", "css.smash") and step.get("press") in STOCK_STICKS
        )
        if (screen not in STOCK_SCREENS or not real_pad
                or fields.get("input.owner") != "native" or fields.get("dialog") != "none"
                or any(not isinstance(v, str) or v in ("", "unknown") for v in fields.values())):
            raise RuntimeError(f"Stock route step {index + 1} lacks a qualified safe input owner")
        if screen == "main_menu":
            if ((fields.get("screen.layer") == "top" and not all(
                    fields.get(key) == value for key, value in routes._main_tab(fields.get("screen.tab")).items()))
                    or fields.get("screen.layer") not in ("top", "submenu")
                    or fields.get("screen.tab") not in ("smash", "vault", "games_and_more")
                    or (fields.get("screen.layer") == "submenu" and fields.get("screen.tab") != "smash")
                    or fields.get("focus.source") != "native" or not fields.get("focus.id")):
                raise RuntimeError("Stock route may navigate canonical top tabs and the native Smash submenu only")
            if fields.get("screen.layer") == "top" and step["press"] == "a" and fields["screen.tab"] != "smash":
                raise RuntimeError("Only stock Smash may be selected from Main")
        elif (fields.get("screen.context") != "smash"
              or fields.get("focus.source") != ("native" if screen == "rules" else native_picker.TILE)):
            raise RuntimeError(f"{screen}: the bridge must positively observe stock offline Smash context")
        if screen == "rules" and not fields.get("focus.id"):
            raise RuntimeError("Rules needs a qualified native ruleset focus")
        tile = step.get("tile")
        if screen in ("stage_select", "css.smash"):
            expected = "sss" if screen == "stage_select" else "css"
            if (not isinstance(tile, dict) or tile.get("screen") != expected
                    or not tile.get("layout") or not tile.get("settled") == "1"
                    or any(not isinstance(v, str) or v in ("", "unknown") for v in tile.values())):
                raise RuntimeError(f"{screen}: calibrated, settled native tile evidence is required at each input")
        elif tile is not None:
            raise RuntimeError("Stock route attached a tile gate to a non-picker screen")
        if optional_capture:
            expected = {"stock-rules-hazards-on": "rules", "stock-smashville": "stage_select",
                        "stock-cpu-ready": "css.smash"}
            if optional_capture not in expected or expected[optional_capture] != screen or optional_capture in stills:
                raise RuntimeError("Stock receipt cue must identify exactly one rules, stage or CSS qualification")
            stills.add(optional_capture)
        if step["press"] == "plus" and index != len(steps) - 1:
            raise RuntimeError("Start is only admitted once from the final stock CSS gate")
        if index and steps[index - 1]["ui"] == fields and steps[index - 1].get("tile") == tile:
            raise RuntimeError("Adjacent stock steps need distinguishable native observations")
        screens.append(screen)
    if (screens[0] != "main_menu" or steps[0]["ui"].get("screen.layer") != "top"
            or [screen for i, screen in enumerate(screens) if i == 0 or screen != screens[i - 1]] != list(STOCK_SCREENS)
            or steps[-1]["press"] != "plus" or steps[-1].get("capture") != "stock-cpu-ready" or stills != STOCK_STILLS
            or next(step for step in steps if step.get("capture") == "stock-smashville")["tile"].get("name") != "Smashville"
            or steps[-1]["tile"].get("local.token") != "placed"):
        raise RuntimeError("Stock route needs Main → Smash rules → Smashville → P1 placed and CPU-ready CSS → Start")
    return steps


def stock_tile(io, step, until, native, after=None):
    fields = step.get("tile")
    if fields is None:
        return None
    while time.monotonic() < until:
        data = native_picker.wait_sample(io, native_picker.TILE, until, after, in_flight=after is not None,
                                         stepping=after is not None)
        native_picker.same_epoch(native, data, in_flight=True)
        native_picker.context(data, fields["screen"])
        if data.values.get("settled") == "1" and routes._fields_match(data, fields):
            native_picker.settled(data)
            return data
        after = data
    raise RuntimeError(f"Stock {step['ui']['screen']} tile gate did not qualify")


def stock_navigation(ctx, calibration, main, cue):
    steps = validate_stock_route(calibration)
    io = routes.BridgePickerIO(ctx)
    cutoff = time.monotonic() + 145
    observed = main
    prior_tile = None
    ledger = []
    try:
        for index, step in enumerate(steps):
            ctx.check_stop()
            until = min(cutoff, time.monotonic() + 15)
            fields = step["ui"]
            armed = routes._armed_native_sample(io, observed, until, "stock Smash", settling=True)
            if not routes._fields_match(armed, fields):
                raise routes._missing_navigation_state("stock Smash", armed, fields)
            tile = stock_tile(io, step, until, armed, prior_tile)
            capture = step.get("capture")
            if capture:
                cue(capture)
                ctx.shot(capture)
            # File each actual input gate before input, including the Start gate.
            ledger.append({"ui": sample(armed), "tile": sample(tile) if tile else None, "pad": step["press"]})
            save(ctx, "stock-route", {"calibration": calibration["calibration"], "steps": ledger})
            if time.monotonic() >= until:
                raise RuntimeError("Stock navigation expired before real pad input")
            press = step["press"]
            if press in STOCK_STICKS:
                ctx.stick(*STOCK_STICKS[press], ms=140)
            else:
                ctx.press(press, 105)
            if index == len(steps) - 1:
                return ledger
            following = steps[index + 1]["ui"]
            if fields.get("screen") != following.get("screen") or fields.get("screen.layer") != following.get("screen.layer"):
                pending = ({"screen": following["screen"], "input.owner": "unknown"},)
                observed = native_picker.wait_scene_transition(
                    io, armed, until, fields, following, label="stock Smash", pending_destinations=pending,
                )
                prior_tile = None
            else:
                observed = native_picker.wait_sample(io, native_picker.UI, until, armed, in_flight=True)
                while routes._fields_match(observed, fields) and not routes._fields_match(observed, following):
                    observed = native_picker.wait_sample(io, native_picker.UI, until, observed, in_flight=True)
                if not routes._fields_match(observed, following):
                    raise routes._missing_navigation_state("stock Smash", observed, following)
                prior_tile = tile
            io.finish()
    finally:
        io.cursor.close()


def validate_attended(plan):
    if (not isinstance(plan, dict) or set(plan) != {"guard", "walk"}
            or plan["guard"] not in ("l", "r", "zl", "zr") or type(plan["walk"]) is not int
            or plan["walk"] not in (-1, 1)):
        raise RuntimeError("Attended stock needs the seat's guard binding and a planned walk-off direction")


def offline_gate(state):
    values = state.values
    screen, context = values.get("screen"), values.get("screen.context")
    if (state.block["name"] != native_picker.UI or state.block["schema"] != "ssbu.ui/1"
            or state.block["filtered"] or not re.fullmatch(r"0x[0-9a-f]{16}", state.clock[0])
            or min(state.clock[1:]) <= 0 or values.get("observation.active") != "yes"
            or screen not in STOCK_SCREENS or values.get("dialog") not in ("none", "unknown")
            or values.get("input.owner") not in ("native", "unknown")
            or any("online" in values.get(k, "").lower() or "wireless" in values.get(k, "").lower()
                   for k in ("focus", "focus.id", "screen.context", "screen.tab"))):
        return None
    if screen == "main_menu":
        layer, tab = values.get("screen.layer"), values.get("screen.tab")
        if not ((layer == "top" and tab in ("smash", "vault", "games_and_more")
                 and routes._fields_match(state, routes._main_tab(tab)))
                or (layer == "submenu" and tab == "smash" and values.get("input.owner") == "native"
                    and values.get("focus.source") == "native")):
            return None
    elif context not in ("smash", "unknown"):
        return None
    fields = ("screen", "dialog", "input.owner", "screen.layer", "screen.tab",
              "screen.context", "focus", "focus.source", "focus.id")
    return {key: values.get(key) for key in fields}


def attended_observe(io, prior, deadline, first=False):
    io.arm(native_picker.UI, min(5, deadline - time.monotonic()))
    while time.monotonic() < deadline:
        state = io.read(native_picker.UI, deadline - time.monotonic())
        native_picker.same_epoch(prior, state, in_flight=True)
        if state.clock[1] < prior.clock[1] or state.clock[2] < prior.clock[2]:
            raise RuntimeError("Stock bridge sample moved backwards")
        if state.clock[1] == prior.clock[1] and state.values != prior.values:
            raise RuntimeError("Stock bridge changed data without a fresh sample")
        gate = offline_gate(state)
        if gate and (not first or gate["screen"] == "main_menu") and (
                state.clock[1] > prior.clock[1] and state.clock[2] > prior.clock[2]):
            return state, gate
        time.sleep(.10)
    raise RuntimeError("No fresh stock Main, Rules, Stage Select or CSS gate")


def attended_tile(io, armed, gate, deadline):
    kind = {"stage_select": "sss", "css.smash": "css"}.get(gate["screen"])
    if kind is None:
        return None
    try:
        remaining = min(2, deadline - time.monotonic())
        if remaining <= 0:
            return None
        data = io.read(native_picker.TILE, remaining)
        native_picker.check_sample(data, native_picker.TILE, pending_placement=True, stepping=True)
    except (RuntimeError, TimeoutError):
        if io.connection != armed.connection:
            raise RuntimeError("Stock tile observation lost the armed bridge connection") from None
        return None
    native_picker.same_epoch(armed, data, in_flight=True)
    if data.values.get("screen") != kind:
        raise RuntimeError("Native stage or CSS tile provider disagrees with the stock screen")
    return data


def attended_tile_fields(data):
    if data is None:
        return {}
    keys = ("screen", "layout", "settled", "name", "form", "local.token", "cpu.token", "cpu.placed.at")
    return {key: data.values[key] for key in keys if data.values.get(key) not in (None, "", "unknown")}


def attended_rules_verified(seen):
    return "stock-rules-hazards-on" in seen or ATTENDED_RULE_STILLS <= seen


def attended_input(gate, answered, seen, tile=None):
    screen = gate["screen"]
    press, witness = answered.get("press"), answered.get("witness")
    if (press not in STOCK_BUTTONS
            and not (press == "x" and screen == "rules")
            and not (press in STOCK_STICKS and screen in ("stage_select", "css.smash"))
            and not (press in ATTENDED_CSS_STICKS and screen == "css.smash")):
        raise RuntimeError("Pad input is outside the stock route")
    if screen == "main_menu" and press == "a" and gate["screen.tab"] != "smash":
        raise RuntimeError("Only the Smash tab can be selected")
    expected = {"stock-rules-hazards-on": "rules", "stock-two-stock": "rules", "stock-hazards-on": "rules",
                "stock-smashville": "stage_select", "stock-cpu-ready": "css.smash"}
    if witness is not None and (expected.get(witness) != screen or witness in seen):
        raise RuntimeError("Attended still witness is out of order or belongs to another screen")
    rules_verified = attended_rules_verified(seen | {witness})
    if ((screen == "stage_select" and press == "a" and (witness != "stock-smashville" or not rules_verified))
            or (screen == "css.smash" and press == "plus"
                and (witness != "stock-cpu-ready" or "stock-smashville" not in seen or not rules_verified))
            or (witness == "stock-cpu-ready" and press != "plus")
            or (witness == "stock-smashville" and press != "a")
            or (press == "plus" and not (screen == "css.smash" or (screen == "rules" and rules_verified)))):
        raise RuntimeError("Rules Save, stage confirm and Start need their current matching witnesses")
    observed = attended_tile_fields(tile)
    if ((witness == "stock-smashville"
         and (observed.get("name", "Smashville") != "Smashville" or observed.get("form", "normal") != "normal"))
            or (witness == "stock-cpu-ready" and any(observed.get(token, "placed") != "placed"
                                                    for token in ("local.token", "cpu.token")))):
        raise RuntimeError("The attendee witness disagrees with the observed stage or fighter slot")
    return press, witness


def rules_keyboard(ctx, cap=4):
    """Observe the native applet opened by the witnessed stock Rules Save action."""
    deadline = time.monotonic() + cap
    cls = "QtSoftwareKeyboardDialog"
    while time.monotonic() < deadline:
        ctx.check_stop()
        nodes = ctx.call("ui.tree", {"target": cls, "visible_only": True},
                         job_cap=max(.1, deadline - time.monotonic()))
        keyboards = [node for node in nodes or [] if node.get("class") == cls and node.get("visible")]
        if keyboards:
            if len(keyboards) != 1:
                raise RuntimeError("Rules Save exposed multiple native naming applets")
            dialog = keyboards[0]
            if (not dialog.get("enabled") or not dialog.get("modality") or not dialog.get("id")
                    or dialog.get("window") != dialog["id"]
                    or not dialog.get("properties", {}).get("isActiveWindow", {}).get("value")):
                raise RuntimeError("Rules Save did not open a qualified active native naming applet")
            identity = dialog["id"]
            text_edit = [node for node in nodes if node.get("class") == "QTextEdit" and node.get("visible")
                         and node.get("name") == "text_edit_osk" and node.get("window") == identity]
            if len(text_edit) != 1:
                raise RuntimeError("Rules naming applet has no unique prefilled name")
            name = text_edit[0].get("properties", {}).get("plainText", {}).get("value")
            if not isinstance(name, str) or not name.strip() or len(name) > 48:
                raise RuntimeError("Rules naming applet needs its existing prefilled name")
            return {"window": identity, "name": name}
        time.sleep(.15)
    return None


def confirm_rules_name(ctx):
    before = rules_keyboard(ctx)
    if before is None:
        return
    # S-28 accepted the visible, already named ruleset with the stock Plus action.
    check = rules_keyboard(ctx)
    if check != before:
        raise RuntimeError("Rules naming applet changed before confirming its prefilled name")
    save(ctx, "stock-rules-keyboard", {"qualified": before, "rechecked": check, "pad": "plus"})
    ctx.press("plus", 105)
    if rules_keyboard(ctx, cap=2) is not None:
        raise RuntimeError("Rules naming applet remained visible after the stock Plus action")
    save(ctx, "stock-rules-keyboard", {"qualified": before, "rechecked": check, "pad": "plus", "closed": True})


def attended_stock(ctx, main, cue):
    io = routes.BridgePickerIO(ctx)
    cutoff = time.monotonic() + ATTENDED_ROUTE_SECONDS
    ledger, seen = [], set()
    prior, phase = main, 0
    folder = Path(ctx.row_dir)
    try:
        for index in range(1, ATTENDED_MAX_INPUTS + 1):
            ctx.check_stop()
            before, gate = attended_observe(io, prior, min(cutoff, time.monotonic() + 12), first=index == 1)
            current_phase = STOCK_SCREENS.index(gate["screen"])
            if current_phase not in (phase, phase + 1):
                raise RuntimeError("Unexpected stock screen transition before attended input")
            phase = current_phase
            tile = attended_tile(io, before, gate, cutoff)
            still = ctx.shot(f"stock-step-{index:02d}")
            if (still.parent != folder or not still.is_file()
                    or ctx.runner.still_records.get(str(still), {}).get("status") not in ("fresh", "same", "unverified")):
                raise RuntimeError("The native runner did not capture a usable current stock still")
            with still.open("rb") as stream:
                sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
            challenge = {"id": uuid.uuid4().hex, "index": index, "still": still.name, "sha256": sha256,
                         "ui": sample(before), "gate": gate, "tile": sample(tile) if tile else None,
                         "seen": sorted(seen)}
            save(ctx, f"stock-observation-{index:02d}", challenge)
            reply = folder / f"stock-response-{index:02d}.json"
            limit = min(cutoff, time.monotonic() + 32)
            while not reply.is_file() and time.monotonic() < limit:
                ctx.check_stop()
                time.sleep(.15)
            if not reply.is_file() or time.monotonic() >= limit:
                raise RuntimeError("No timely attended confirmation; no input was sent")
            if reply.is_symlink():
                raise RuntimeError("Stock response must belong to the owned row directory")
            answered = json.loads(reply.read_bytes())
            if (not isinstance(answered, dict) or answered.get("id") != challenge["id"] or answered.get("sha256") != sha256
                    or not isinstance(answered.get("description"), str) or not answered["description"].strip()):
                raise RuntimeError("Stock response must attest this step's exact still and observed focus")
            if answered.get("press") == "abort":
                raise RuntimeError("Attendant stopped the stock route")
            press, witness = attended_input(gate, answered, seen, tile)
            recheck, rechecked_gate = attended_observe(io, before, min(limit, time.monotonic() + 6))
            if gate != rechecked_gate:
                raise RuntimeError("Stock UI changed after the witnessed still; no input was sent")
            confirmed_tile = attended_tile(io, recheck, gate, limit)
            before_tile, after_tile = attended_tile_fields(tile), attended_tile_fields(confirmed_tile)
            if before_tile and any(after_tile.get(key) != value for key, value in before_tile.items()):
                raise RuntimeError("Stock picker changed after the witnessed still; no input was sent")
            attended_input(gate, answered, seen, confirmed_tile)
            if witness:
                seen.add(witness)
                cue(witness)
            ledger.append({"observation": challenge, "response": answered, "before_press": sample(recheck),
                           "tile_before_press": sample(confirmed_tile) if confirmed_tile else None})
            save(ctx, "stock-route", {"attendance": "real pad, same-boot native gates and native stills", "steps": ledger})
            ctx.check_stop()
            if time.monotonic() >= limit:
                raise RuntimeError("Attended input expired before dispatch")
            if press in ATTENDED_CSS_STICKS:
                x, y, duration = ATTENDED_CSS_STICKS[press]
                ctx.stick(x, y, ms=duration)
            elif press in STOCK_STICKS:
                ctx.stick(*STOCK_STICKS[press], ms=140)
            else:
                ctx.press(press, 105)
            if press == "plus":
                if gate["screen"] == "css.smash":
                    return
                confirm_rules_name(ctx)
            prior = recheck
            io.finish()
        raise RuntimeError(f"Attended stock route exceeded {ATTENDED_MAX_INPUTS} inputs")
    finally:
        io.cursor.close()


def first_values(lines, scene):
    matches = []
    for line in lines:
        match = FIRST_NATIVE.search(line)
        if match and tuple(int(value, 16) for value in match.groups()[:2]) == (scene["mode"], scene["melee"]):
            values = dict(zip(NATIVE_VALUES, (int(value) if value else None for value in match.groups()[2:])))
            matches.append({"line": line, "values": values})
    if len(matches) != 1:
        raise RuntimeError(f"Expected one first-fighter marker for native tuple {scene['mode']:#x}/{scene['melee']:#x}")
    return matches[0]


def hazard_loan(lines):
    events = [match for line in lines if (match := HAZARD_LOAN.search(line))]
    if (len(events) < 2 or events[0][3] != "0" or events[-1][1] != "release"
            or any(event[1] != "borrow" for event in events[:-1])
            or any(event.groups()[1:3] != events[0].groups()[1:3] for event in events)):
        raise RuntimeError("Expected a same-stage Hazards Off borrow followed by release before stock entry")
    return [event[0] for event in events]


def hazard_release_for(borrow, lines):
    events = [match for line in lines if (match := HAZARD_LOAN.search(line))]
    original = HAZARD_LOAN.search(borrow)
    if (original is None or original[1] != "borrow" or original[3] != "0" or len(events) != 1
            or events[0][1] != "release" or events[0].groups()[1:3] != original.groups()[1:3]):
        raise RuntimeError("The recorded Training hazard borrow did not release before stock entry")
    return [original[0], events[0][0]]


def slow_slot_release(lines):
    events = [match for line in lines if (match := SLOW_RELEASE.search(line))]
    if not events or any(int(event[1], 16) == 0 or int(event[3]) == int(event[4])
                         or any(not 0 <= int(value) <= 65535 for value in event.groups()[2:])
                         for event in events):
        raise RuntimeError("No distinct native held/original slow-slot words were observed around Training departure")
    return [{"table": event[1], "slot": int(event[2]), "held": int(event[3]),
             "original": int(event[4]), "line": event[0]} for event in events]


def live_vs(state):
    mode = state.get("scene", {})
    frame = mode.get("frame")
    return (type(frame) is int and mode.get("class") == "local_vs" and mode.get("ldn") in ("none", "off")
            and mode.get("netplay") is False and mode.get("battle") is True and mode.get("init") is True)


def vs_frame(ctx, *, after=0, accept=None, cap=8):
    def qualifying(state):
        if not live_vs(state) or state["scene"]["frame"] <= after or set(state["fighters"]) != {0, 1}:
            return False
        if any(type(body.get("frame")) is not int or body["frame"] <= after for body in state["fighters"].values()):
            return False
        return accept is None or accept(state["fighters"])
    return routes.wait_native(ctx, qualifying, cap=cap, fresh=("scene", "fighters"), every=.08)


def vs_same_match(first, later):
    keys = ("mode", "melee", "class", "battle", "netplay")
    if any(first["scene"].get(key) != later["scene"].get(key) for key in keys):
        raise RuntimeError("Stock match scene changed during evidence collection")


def held_guard(ctx, initial, button, cue):
    frame = initial["scene"]["frame"]
    ids = routes.native_state(ctx, fresh=("status_names",)).get("status_ids", {})
    guard_damage = ids.get("FIGHTER_STATUS_KIND_GUARD_DAMAGE")
    breaks = {ids[name] for name in GUARD_BREAK_IDS if name in ids}
    cue("native-p1-held-guard")
    deadline = time.monotonic() + 8
    observations = []
    ctx.call("input.button", {"button": button, "state": "press", "duration_ms": 9000, "lease_ms": 9000})
    try:
        while time.monotonic() < deadline:
            state = vs_frame(ctx, after=frame, cap=min(4, max(.2, deadline - time.monotonic())))
            vs_same_match(initial, state)
            body = state["fighters"][0]
            frame = state["scene"]["frame"]
            observations.append({"frame": frame, "fighter": body})
            if body["dead"] != 0 or body["stock"] != 2:
                break
            if body["status"] in breaks:
                cue("native-p1-shield-break")
                ctx.shot("native-p1-shield-break")
                break
    finally:
        ctx.call("input.button", {"button": button, "state": "release", "duration_ms": 1, "lease_ms": 150})
    return {"native_guard_damage": [sample for sample in observations if sample["fighter"]["status"] == guard_damage],
            "native_break": [sample for sample in observations if sample["fighter"]["status"] in breaks],
            "break_ids": sorted(breaks), "observations": observations,
            "film_review": "Confirm a CPU attack on the visible P1 shield, then the shield shatter and stun."}


def stock_ko(ctx, initial, direction, cue):
    frame = initial["scene"]["frame"]
    state = initial
    for _ in range(10):
        vs_same_match(initial, state)
        player = state["fighters"][0]
        if player["dead"] == 1 or player["stock"] == 1:
            break
        if player["stock"] != 2 or player["dead"] != 0:
            raise RuntimeError("P1 left the two-stock live walk-off baseline")
        ctx.stick(direction, 0, ms=450)
        state = vs_frame(ctx, after=frame, cap=4)
        frame = state["scene"]["frame"]
    vs_same_match(initial, state)
    if state["fighters"][0]["dead"] != 1 and state["fighters"][0]["stock"] != 1:
        raise RuntimeError("The bounded real-pad walk-off did not produce a native KO")
    cue("native-p1-death-or-stock-loss")
    ctx.shot("native-p1-death-or-stock-loss")
    after = vs_frame(ctx, after=state["scene"]["frame"],
                     accept=lambda fighters: fighters[0]["stock"] == 1 and fighters[0]["dead"] == 0, cap=20)
    vs_same_match(initial, after)
    cue("normal-respawn")
    ctx.shot("normal-respawn")
    return state, after


def local_smash_ko(ctx, stock_route=None, attended=None):
    if (stock_route is None) == (attended is None):
        raise RuntimeError("Select one calibrated or attended local Smash route")
    receipt_root = Path(ctx.runner.out)
    if attended is None:
        if stock_route.get("synthetic") is True:
            raise RuntimeError("Synthetic stock routes cannot drive a real pad")
        validate_stock_route(stock_route)
        mounted = json.loads((receipt_root / "preload/muted-preload.json").read_bytes())["plugins"]
        if any(mounted.get(name) != digest for name, digest in stock_route["plugins"].items()):
            raise RuntimeError("Stock route calibration bridge or tile provider differs from the mounted lineup")
    else:
        validate_attended(attended)
    controls = attended if attended is not None else stock_route
    fixture = json.loads((Path(ctx.runner.out) / "ko-fixture/ko-fixture.json").read_bytes())
    baseline = inventory(ctx)
    offset = save_log_offset(ctx)
    main = ui(ctx, screen="main_menu")
    if main.clock[0] != fixture["main"]["clock"][0]:
        raise RuntimeError("KO fixture belongs to another boot")
    film.fullscreen(ctx)
    with film.take(ctx, "local-smash-cpu-ko", cap=510 if attended else 275, stop_after_body=True, backend="native") as cue:
        if attended is None:
            stock_navigation(ctx, stock_route, main, cue)
        else:
            attended_stock(ctx, main, cue)
        before = vs_frame(ctx, accept=lambda f: all(f[i]["dead"] == 0 and f[i]["stock"] == 2 for i in (0, 1)), cap=40)
        io = routes.BridgePickerIO(ctx)
        try:
            current = native_picker.check_sample(io.read(native_picker.UI, 5), native_picker.UI, loading_ui=True)
            same_boot(main, current)
        finally:
            io.cursor.close()
        cue("live-local-smash")
        ctx.shot("local-smash-armed")
        # The first fighter diagnostic is latched in the same process before its native update.
        # This is only the first bridge poll and is retained separately.
        at_entry = new_log(offset)
        speed = routes.native_state(ctx, fresh=("scene", "speed"))
        vs_same_match(before, speed)
        shield = held_guard(ctx, before, controls["guard"], cue)
        live = vs_frame(ctx, after=before["scene"]["frame"],
                        accept=lambda f: f[0]["stock"] == 2 and f[0]["dead"] == 0)
        ko, after = stock_ko(ctx, live, controls["walk"], cue)
    lines = new_log(offset)
    restores = [line for line in lines if PLACEMENT.search(line)]
    if restores:
        raise RuntimeError("TrainingRooms restore markers appeared around a real KO")
    if any(HAZARD_LOAN.search(line) and "event=borrow" in line for line in lines):
        raise RuntimeError("StageLoad opened a hazards loan after leaving practice")
    save(ctx, "ko-proof", {"earliest_bridge_poll": before, "ko": ko, "respawn": after,
                          "same_boot": current.clock[0], "restore_lines": restores,
                          "files": unchanged(ctx, baseline, "local-smash")})
    save(ctx, "local-smash-negative", {"entry_log": at_entry, "aggregate_speed": speed.get("speed"),
                                      "shield": shield, "fixture": fixture})
    entry = first_values(lines, before["scene"])
    original = fixture["native_baseline"]["values"]
    restored = entry["values"]
    keys = ("shield_bits", "rate_code", "update_rate", "step_bits")
    if (any(original[key] is None or restored[key] is None or original[key] != restored[key] for key in keys)
            or original["shield_bits"] == 0 or restored["hazard"] != 1):
        raise RuntimeError("First native VS values do not match the original shield/speed baseline and stock Hazards On")
    return save(ctx, "first-native-vs-frame", {"baseline": fixture["native_baseline"], "first_vs": entry,
                "bridge_mode": before["scene"], "earliest_bridge_poll": before["scene"]["frame"],
                "shield_break": "native break status; film review required" if shield["native_break"] else "unverified pending film review",
                "hazards": "Confirm Smashville's center platform moves in the stock ruleset film."})
