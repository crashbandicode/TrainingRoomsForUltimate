"""Bind a release proof packet to its audited direct observation implementation."""
import hashlib
import importlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
PIN = "release-evidence.json"
ARTIFACT_KEYS = {"commit", "nro_sha256", "elf_sha256", "profile"}
ROUTES = {
    "setup_training", "recording_reset", "quit_and_return", "prepare_ko_save",
    "external_load", "climbers_human", "climbers_player_record_play",
    "climbers_record_play", "climbers_reaction", "climbers_solo",
    "climbers_live_loss", "cpu_lockout", "prepare_ko", "local_smash_ko",
}
WAITING_ROUTES = set()
TRAINING_ROUTES = ROUTES
RESERVED = {PIN, "rows.json", "steps.py", "release_steps.py", "release_evidence.py",
            "climbers_trace.py", "practice_observation.py", "attend.py", "scan.py"}
FILENAME = re.compile(r"[a-zA-Z_][a-zA-Z_0-9-]*\.(?:py|json)")
SYMBOL = re.compile(r"[a-zA-Z_][a-zA-Z_0-9]*")


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def require_digest(value, size=64):
    if not isinstance(value, str) or not re.fullmatch(f"[0-9a-f]{{{size}}}", value):
        raise ValueError("Release evidence identities must be explicit full lowercase hashes")
    return value


def read_spec(path, *, pin, artifact, required):
    path = Path(path)
    if digest(path) != require_digest(pin):
        raise ValueError("Release evidence spec does not match its recorded SHA-256")
    spec = json.loads(path.read_bytes())
    if (not isinstance(spec, dict) or set(spec) != {"schema", "artifact", "files", "routes"}
            or spec["schema"] != 1 or spec["artifact"] != artifact
            or not isinstance(artifact, dict) or set(artifact) != ARTIFACT_KEYS
            or artifact["profile"] != "release"):
        raise ValueError("Release evidence spec does not bind the exact release source, NRO and ELF")
    require_digest(artifact["commit"], 40)
    for name in ("nro_sha256", "elf_sha256"):
        require_digest(artifact[name])
    files, routes = spec["files"], spec["routes"]
    if (not isinstance(files, dict) or not isinstance(routes, dict) or not required <= routes.keys()
            or not routes.keys() <= ROUTES):
        raise ValueError("Release evidence spec lacks required direct observation routes")
    for filename, sha256 in files.items():
        candidate = path.parent / filename
        if (not FILENAME.fullmatch(filename) or filename in RESERVED or candidate.is_symlink()
                or not candidate.is_file() or digest(candidate) != require_digest(sha256)):
            raise ValueError(f"Unpinned or invalid direct observation file {filename}")
    for name, entry in routes.items():
        if (not isinstance(entry, list) or len(entry) != 2
                or not isinstance(entry[0], str) or not isinstance(entry[1], str)
                or not SYMBOL.fullmatch(entry[0]) or not SYMBOL.fullmatch(entry[1])
                or f"{entry[0]}.py" not in files):
            raise ValueError(f"Invalid direct observation entrypoint for {name}")
    return spec


def require_live_spec(ctx):
    plan = ctx.runner.plan
    plugin = plan.get("target", {}).get("plugin", {})
    artifact = {key: plugin.get(key) for key in ARTIFACT_KEYS}
    required = WAITING_ROUTES if plan.get("about") == "Session Gate solo-waiting" else TRAINING_ROUTES
    path = HERE / PIN
    try:
        return read_spec(path, pin=plugin.get("evidence_sha256"), artifact=artifact, required=required)
    except (OSError, ValueError) as error:
        raise RuntimeError(f"Exact shipped release evidence binding failed: {error}") from error


def run(ctx, name, **options):
    spec = require_live_spec(ctx)
    module, function = spec["routes"][name]
    if str(HERE) not in sys.path:
        sys.path.insert(0, str(HERE))
    loaded = importlib.import_module(module)
    if (Path(loaded.__file__).resolve() != HERE / f"{module}.py"
            or not callable(implementation := getattr(loaded, function, None))):
        raise RuntimeError(f"Unexpected direct observation entrypoint for {name}")
    return implementation(ctx, **options)
