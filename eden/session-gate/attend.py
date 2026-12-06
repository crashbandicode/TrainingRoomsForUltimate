"""Read or answer one native local-Smash observation on the admitted Eden host."""
import argparse
import hashlib
import json
import os
from pathlib import Path
from tempfile import NamedTemporaryFile


def read_pending(directory):
    for request in sorted(directory.glob("stock-observation-*.json")):
        fields = json.loads(request.read_bytes())
        reply = directory / f"stock-response-{fields['index']:02d}.json"
        if not reply.exists():
            return fields, reply
    raise RuntimeError("No stock observation is awaiting attendance")


def send(fields, reply, identity, press, description, witness):
    if fields["id"] != identity or not description or not description.strip():
        raise RuntimeError("Read the latest original still and attest its exact observation ID and visible focus")
    still = reply.parent / fields["still"]
    if still.parent != reply.parent or still.is_symlink():
        raise RuntimeError("Original still must belong to this proof row")
    with still.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if digest != fields["sha256"]:
        raise RuntimeError("Original still changed before attendance")
    response = {"id": identity, "sha256": digest, "press": press, "description": description, "witness": witness}
    with NamedTemporaryFile(dir=reply.parent, prefix=".stock-answer-", delete=False) as stream:
        temporary = Path(stream.name)
        try:
            stream.write((json.dumps(response) + "\n").encode("utf-8"))
            stream.close()
            os.link(temporary, reply)
        finally:
            temporary.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("row", type=Path, help="the admitted run's out/local-smash-ko directory")
    parser.add_argument("--id", help="observation ID from this row")
    parser.add_argument("--press", choices=("left", "right", "up", "down", "a", "b", "x", "plus", "stick-left",
                                            "stick-right", "stick-up", "stick-down", "css-left-long", "css-down-left", "abort"))
    parser.add_argument("--description", help="describe the visible screen and currently selected item from the still")
    parser.add_argument("--witness", choices=("stock-rules-hazards-on", "stock-two-stock", "stock-hazards-on",
                                              "stock-smashville", "stock-cpu-ready"))
    args = parser.parse_args()
    if bool(args.press) != bool(args.id) or bool(args.press) != bool(args.description):
        parser.error("either inspect only, or provide --id, --press and --description")
    try:
        fields, reply = read_pending(args.row.resolve())
        if args.press:
            send(fields, reply, args.id, args.press, args.description, args.witness)
        else:
            print(json.dumps({**fields, "still_path": str(reply.parent / fields["still"])}, indent=2))
    except (RuntimeError, OSError, ValueError) as exc:
        parser.exit(1, str(exc) + "\n")


if __name__ == "__main__":
    main()
