"""Check the public dynamic symbols of the linked TrainingRooms release ELF."""
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from elf_symbols import load


# Skyline's entry, init/fini and libstd shims, then TrainingRooms' public APIs and trace points.
PUBLIC = {
    "main", "__custom_init", "__custom_fini",
    "__pthread_key_create", "__pthread_key_delete", "__pthread_mutex_lock",
    "training_rooms_state_export_v1", "trainingrooms_late_hud_v1",
    "tr_combo_attempt_v1", "tr_combo_fighter_v1", "tr_combo_link_v1",
    "tr_combo_listed_v1", "tr_combo_saved_v1", "tr_cycle_badges_v1",
    "tr_intro_posted_v1", "tr_seq_plan_v1", "tr_seq_saved_v1", "tr_seq_step_v1",
}


def public_symbols(path):
    elf, sections = load(path)
    _, offset, size = sections[".dynsym"]
    _, start, length = sections[".dynstr"]
    strings = elf[start:start + length]
    result = set()
    for name, info, other, section, _, _ in struct.iter_unpack("<IBBHQQ", elf[offset:offset + size]):
        # Defined, non-local symbols with default or protected visibility can bind across NROs.
        if name and section and (info >> 4) and (other & 3) in (0, 3):
            result.add(strings[name:strings.index(b"\0", name)].decode())
    return result


if __name__ == "__main__":
    found = public_symbols(sys.argv[1])
    for label, names in (("unexpected", found - PUBLIC), ("missing", PUBLIC - found)):
        if names:
            print(f"{label} release exports: {', '.join(sorted(names))}", file=sys.stderr)
    if found != PUBLIC:
        sys.exit(1)
    print(f"TrainingRooms release exports: {len(found)} expected names")
