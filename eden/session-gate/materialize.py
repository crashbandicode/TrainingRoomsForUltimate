"""Materialize an offline rehearsal or a build-pinned Session Gate packet."""
import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import release_evidence
PLAYBOOK = Path("/home/intpa/ssbu-mod-playbook")
PLAYBOOK_COMMIT = "676d2cfe339bbd6f600129319639ad45ddeb1825"
ROOT = HERE.parents[1]
BASE = "2bbc02fa280794a8809da5654a4c12341b061a2b"
MACROS = {
    "record-popup": "hw-recordings",
    "record-cpu": "hw-recordings",
    "play-cpu": "hw-recordings",
    "play-player": "hw-recordings",
    "ice-climbers-probe": None,
    "record-player": "hw-recordings",
    "ldn-leave-stock": "tr-smoke",
    "ldn-rooms-back": "tr-smoke",
}


def git(directory, *args):
    return subprocess.check_output(["git", "-C", str(directory), *args], text=True).strip()


def digest(file):
    with file.open("rb") as opened:
        return hashlib.file_digest(opened, "sha256").hexdigest()


def check_hook(spec, reason, *, effect=False, args=None):
    step = {"run": spec, "check": True, "reason": reason}
    if effect:
        step["effect"] = True
    if args:
        step["args"] = args
    return step


def local(name, reason, **kwargs):
    return check_hook("release_steps.py:" + name, reason, **kwargs)


def row(name, before, after, description, step, *, minutes, test=False):
    value = {"id": name, "claim": description, "role": "test" if test else "setup",
             "start": before, "end": after, "on_failure": "stop", "budget_min": minutes, "on": "offline",
             "steps": [step]}
    return value


def plan_rows(waiting, stock_route=None, attended=None):
    boot = [
        row("preload", "frontend", "preload", "Claim, mute and qualify private full-card configuration",
            local("install_guard", "Use the lane's explicit network admission before load", args={"waiting": waiting}),
            minutes=1),
        row("main", "preload", "main", "Load once and reach stock Main on the owned bridge",
            local("start_title", "Compose the shared load, bridge and Main gates"), minutes=8),
        row("training", "main", "training", "Battlefield Mario versus Mario and verified recording settings",
            local("setup_training", "Set only the switches needed for both capture cases", args={"waiting": waiting}),
            minutes=5),
    ]
    if waiting:
        return boot + [
            row("solo-waiting", "training", "solo-waiting", "Enter one-occupant Local Wireless from stock Main",
                local("open_waiting", "Chain the native Training exit and shared Local Wireless host route"),
                minutes=4),
            row("waiting-reset", "solo-waiting", "solo-waiting", "Accepted waiting L+R+A discards a moving P1 take",
                local("recording_reset", "Compare native relocation, capture and private library inventory",
                      effect=True, args={"scene": "lobby", "role": "player", "label": "waiting-reset"}),
                minutes=2, test=True),
            row("waiting-end", "solo-waiting", "solo-waiting", "Close the solo room during a new take; re-entry is idle",
                local("end_waiting", "Bind leave and fresh visit to the same boot and compare private storage",
                      effect=True), minutes=4, test=True),
        ]
    return boot + [
        row("training-reset", "training", "training", "Native L+R+A discards a moving CPU take",
            local("recording_reset", "Compare native relocation, capture and private library inventory",
                  effect=True, args={"scene": "training", "role": "cpu", "label": "training-reset"}),
            minutes=2, test=True),
        row("training-quit", "training", "training", "Quit during fresh capture and re-enter with a different CPU",
            local("quit_and_return", "Witness Training CSS and fresh idle re-entry without saving", effect=True),
            minutes=3, test=True),
        row("ko-save", "training", "training", "Bind a native two-role save for accepted external Load and both stock bouts",
            local("prepare_ko_save", "Switch on KO auto-load and retain the native bound save bytes and chord receipt"),
            minutes=2),
        row("external-load-during-take", "training", "training", "An accepted external Load discards a moving take",
            local("external_load", "Use the shared native Load route with scoped hooks, pose and library evidence",
                  effect=True), minutes=3, test=True),
        row("ice-climbers-human", "training", "training", "Native human P1 Ice Climbers baseline for partner timing",
            local("climbers_human", "Record both actors during the fixed mapped move and three jabs", effect=True),
            minutes=4, test=True),
        row("ice-climbers-player-record-play", "training", "training", "Ordinary P1 Ice Climbers record and playback remain unchanged",
            local("climbers_player_record_play", "Observe P1 and partner follow-through against the native human baseline",
                  effect=True), minutes=4, test=True),
        row("ice-climbers-record-play", "training", "training", "Ice Climbers CPU leader and partner jab during record and playback",
            local("climbers_record_play", "Compare human, CPU capture and CPU playback on the same native inputs", effect=True),
            minutes=5, test=True),
        row("ice-climbers-reaction", "training", "training", "Fixed inward Aerial Drift reaches Nana through native follow",
            local("climbers_reaction", "Compare the real hitstun-triggered aerial with drift unset and with In selected",
                  effect=True), minutes=5, test=True),
        row("ice-climbers-solo", "training", "training", "An absent CPU partner leaves the leader's fixed take unchanged",
            local("climbers_solo", "Prove native partner absence and retain the exact leader input frames", effect=True),
            minutes=5, test=True),
        row("ice-climbers-live-loss", "training", "training", "A linked Nana becomes lost while the leader continues",
            local("climbers_live_loss", "Retain the same native leader and observe the link go present to absent",
                  effect=True), minutes=5, test=True),
        row("cpu-lockout", "training", "training", "CPU-role Lockout owns neutral input on- and offstage",
            local("cpu_lockout", "Collect stock and delivered CPU pads on the same native frame clock",
                  effect=True), minutes=5, test=True),
        row("ko-fixture", "training", "main", "Arm a real save, Infinite Shield, 1/2 speed, and the opposite Training hazard rule",
            local("prepare_ko", "Bind the save and prove the native practice loans before stock entry"), minutes=3),
        row("local-smash-ko", "main", "local-vs-respawn",
            "Two offline one-stock bouts prove native first values, shield recovery and actual KO in both directions",
            local("local_smash_ko", "Use qualified offline pad gates and preserve native and film evidence",
                  effect=True, args={"attended": attended} if attended is not None else
                  {"stock_route": stock_route} if stock_route is not None else None), minutes=9 if attended else 5, test=True),
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--boot", choices=("training-and-ko", "solo-waiting"), required=True)
    parser.add_argument("--out", type=Path, required=True)
    pin = parser.add_mutually_exclusive_group(required=True)
    pin.add_argument("--structure-only", action="store_true")
    pin.add_argument("--nro", type=Path)
    parser.add_argument("--elf", type=Path)
    parser.add_argument("--release-spec", type=Path)
    parser.add_argument("--release-spec-sha256")
    parser.add_argument("--source-tree", type=Path, default=ROOT, help="clean candidate source checkout")
    parser.add_argument("--source-commit")
    parser.add_argument("--playbook", type=Path, default=PLAYBOOK, help="exact pinned playbook checkout")
    approach = parser.add_mutually_exclusive_group()
    approach.add_argument("--stock-route", type=Path, help="qualified native stock Smash real-pad route")
    approach.add_argument("--attended-stock", action="store_true", help="attended same-boot still and single-tap gates")
    parser.add_argument("--guard", choices=("l", "r", "zl", "zr"), help="the attended seat's stock guard binding")
    parser.add_argument("--walk", type=int, choices=(-1, 1), help="the attended seat's planned walk-off direction")
    args = parser.parse_args()
    build_pins = (args.nro, args.source_commit, args.elf, args.release_spec, args.release_spec_sha256)
    if any(build_pins) and not all(build_pins):
        parser.error("provide --nro, --source-commit, --elf, --release-spec and --release-spec-sha256 together")
    playbook = args.playbook.resolve()
    if git(playbook, "rev-parse", "HEAD") != PLAYBOOK_COMMIT:
        parser.error("use an exact checkout of the pinned playbook with --playbook")
    waiting = args.boot == "solo-waiting"
    if (args.stock_route or args.attended_stock) and waiting:
        parser.error("stock routes are for the offline stock Smash boot only")
    if args.attended_stock != (args.guard is not None and args.walk is not None) or (
            not args.attended_stock and (args.guard is not None or args.walk is not None)):
        parser.error("--attended-stock requires exactly --guard and --walk for the active seat")
    if args.nro and not waiting and not (args.stock_route or args.attended_stock):
        parser.error("select either --stock-route or --attended-stock for pinned local Smash")
    attended = {"guard": args.guard, "walk": args.walk} if args.attended_stock else None
    stock_route = None
    if args.stock_route:
        sys.path[:0] = [str(HERE), str(playbook / "tools/eden-runner")]
        from steps import validate_stock_route
        stock_route = json.loads(args.stock_route.read_bytes())
        if args.nro and stock_route.get("synthetic") is True:
            parser.error("synthetic rehearsal inputs cannot be used in a pinned proof packet")
        try:
            validate_stock_route(stock_route)
        except RuntimeError as error:
            parser.error(str(error))
    output = args.out.resolve()
    if output.exists() and any(output.iterdir()):
        parser.error("choose an empty packet directory")
    target = spec = None
    if args.nro:
        source_tree = args.source_tree.resolve()
        commit = git(source_tree, "rev-parse", "--verify", f"{args.source_commit}^{{commit}}")
        if not re.fullmatch(r"[0-9a-f]{40}", args.source_commit) or commit != args.source_commit:
            parser.error("specify the full frozen source commit")
        if (git(source_tree, "rev-parse", "HEAD") != commit or
                git(source_tree, "status", "--porcelain", "--untracked-files=all")):
            parser.error("the pinned source tree must be at the exact clean candidate")
        if subprocess.run(["git", "-C", str(source_tree), "merge-base", "--is-ancestor", BASE, commit]).returncode:
            parser.error("candidate source does not descend from the audited release")
        if not args.nro.is_file() or args.nro.name != "libtraining_rooms.nro":
            parser.error("provide the actual built libtraining_rooms.nro")
        with args.nro.open("rb") as installed:
            installed.seek(0x10)
            if installed.read(4) != b"NRO0":
                parser.error("pin is not a Switch NRO")
        if not args.elf.is_file():
            parser.error("provide the ELF linked into that release NRO")
        with args.elf.open("rb") as linked:
            if linked.read(4) != b"\x7fELF":
                parser.error("pin is not an ELF file")
        artifact = {"commit": commit, "profile": "release", "nro_sha256": digest(args.nro),
                    "elf_sha256": digest(args.elf)}
        required = release_evidence.WAITING_ROUTES if waiting else release_evidence.TRAINING_ROUTES
        try:
            spec = release_evidence.read_spec(args.release_spec, pin=args.release_spec_sha256,
                                              artifact=artifact, required=required)
        except (OSError, ValueError) as error:
            parser.error(str(error))
        target = {"plugin": {"tree": str(source_tree), **artifact,
                             "evidence_sha256": args.release_spec_sha256}}
    output.mkdir(parents=True, exist_ok=True)
    for filename in ("steps.py", "release_steps.py", "release_evidence.py", "climbers_trace.py",
                     "practice_observation.py"):
        shutil.copy2(HERE / filename, output / filename)
    if spec is not None:
        shutil.copy2(args.release_spec, output / release_evidence.PIN)
        for filename in spec["files"]:
            shutil.copy2(args.release_spec.parent / filename, output / filename)
    if attended:
        shutil.copy2(HERE / "attend.py", output / "attend.py")
    (output / "segments").mkdir()
    segments = {}
    for name, family in MACROS.items():
        if waiting and name in ("play-cpu", "play-player", "ice-climbers-probe"):
            continue
        filename = f"{name}.edenmacro.json"
        original = (playbook / "tools/eden-runner/library/packets" / family / "segments" / filename
                    if family else HERE / filename)
        shutil.copy2(original, output / "segments" / filename)
        segments[name] = {"file": f"segments/{filename}", "sha256": digest(original), "cap": 20}
    manifest = {"game_id": "01006A800016E000", "about": f"Session Gate {args.boot}",
                "start": "frontend", "auto_main": False, "early_stop": False,
                "segments": segments, "gates": {}, "rows": plan_rows(waiting, stock_route, attended)}
    if target is not None:
        manifest["target"] = target
    (output / "rows.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(output / "rows.json")


if __name__ == "__main__":
    main()