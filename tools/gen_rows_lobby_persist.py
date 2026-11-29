#!/usr/bin/env python3
"""Write `data/tables/rows_lobby_persist.ROWS.tsv` (rc.6, the waiting room's Training partners and behavior
persist) from the owned 13.0.5 main ELF.

    python3 -I tools/gen_rows_lobby_persist.py <main-13.0.5.elf> <out.tsv>

The rows below are the source of truth for labels, kinds and notes; the guard bytes come from the ELF, and the host test
`native_seams::tests::compared_rows_match_the_owned_elf` re-checks them on every `cargo test`.
"""
import struct
import sys

GROUP = "lobby_persist"
SCAN = "Card scan 2026-11-09 (card-20261105T131402Z/plugins, scan-offsets.py 2b3281b3de9d2e1a): no plugin refers to it."
ROWS = [
    ("lobby_persist.entry_applied", 0x13CE1B4, "SeamKind::Hook { form: HookForm::Inline, placement: Placement::Mid }",
     "Mid-function inline hook on `ldr w8,[x23,#0x150]` in the waiting room's entry (FUN_013cdd00, a .rodata pointer at "
     "0x3c91bb0), right after the last panel default: every partner path joins at 0x13ce1ac and its `bl 0x377aee0` returns "
     "here. x23 = the scene holder; panel = [[x23+0x130]+0x80]. The callback writes the saved pair into the panel and calls "
     "the row handler (lobby_persist.row_handler). 4 past an 8-byte boundary: a far form replaces 0x13ce1b4..0x13ce1c4 "
     "(two x23 loads, cmn, orr, cset; none PC-relative); no branch in .text targets 0x13ce1b8..0x13ce1c4, the function "
     "0x13cdd00..0x13ce550 has no x16/x17 operand, NZCV is dead here (the bl before it; cmn at 0x13ce1bc sets it again). "
     + SCAN),
    ("lobby_persist.entry_defaults", 0x13CE020, "SeamKind::Relied",
     "The entry's behavior default the apply relies on: `ldr x8,[x23,#0x130]; ldr x8,[x8,#0x80]` (holder -> controller -> "
     "panel), `str w9(=7),[x8,#0x428]` (Attack) and the label set on panel+0x270, then the partner rows' choice set "
     "(FUN_01bc96d0)."),
    ("lobby_persist.entry_partners", 0x13CE174, "SeamKind::Relied",
     "The entry's partner default: the offered values at panel+0x438/+0x440 searched for 4, `str w9(=4),[x8,#0x420]` "
     "(Automatic) and its label on panel+0x230, then the list animation; ends where the entry hook starts."),
    ("lobby_persist.setter_entry", 0x1BC83B4, "SeamKind::Hook { form: HookForm::Inline, placement: Placement::AfterPrologue }",
     "Inline hook on `ldr w8,[x1]`, the first instruction after the row handler's prologue (FUN_01bc83a0, referenced only "
     "from .rodata 0x3cfe498): x0 = ctx (panel = [ctx+8]), x1 = &row, x2 = &index. The callback reads them and saves the "
     "player's change; it writes nothing to the game. 4 past an 8-byte boundary: a far form replaces 0x1bc83b4..0x1bc83c4 "
     "(ldr, ldr, cmp, ldr, b.eq relocated); no branch in .text targets 0x1bc83b8..0x1bc83c4, the function has no x16/x17 "
     "operand, NZCV is dead here (cmp at 0x1bc83bc sets it first). " + SCAN),
    ("lobby_persist.row_handler", 0x1BC83A0, "SeamKind::Called",
     "The row handler the apply calls with a ctx whose +8 is the panel, after writing the value it then finds stored: "
     "row 0 takes the offered value at the index (an index past the vector traps: the apply passes the value's own "
     "index), row 1 tail-calls 0x1bc8640."),
    ("lobby_persist.partners_label", 0x1BC8424, "SeamKind::Relied",
     "Row 0's equal-value path: `ldr w3,[x19,#0x420]; cmp w3,w20; b.ne` then `str w20,[x19,#0x420]` and the label only "
     "(Automatic through 0x377a120, a count through 0x377a280); no slide, no sound."),
    ("lobby_persist.behavior_label", 0x1BC8640, "SeamKind::Called",
     "Row 1's helper `(panel, value, index)`: equal to panel+0x428 -> `str w19,[x20,#0x428]` and the label on panel+0x270 "
     "only (Stop / Attack); a different value slides and plays the sound."),
]


def sections(elf):
    shoff, = struct.unpack_from("<Q", elf, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", elf, 0x3A)
    headers = [struct.unpack_from("<IIQQQQ", elf, shoff + i * shentsize) for i in range(shnum)]
    strtab = headers[shstrndx][4]
    out = {}
    for name, _t, _f, addr, off, size in headers:
        end = elf.index(b"\0", strtab + name)
        out[elf[strtab + name:end].decode()] = (addr, off, size)
    return out


def main():
    elf = open(sys.argv[1], "rb").read()
    addr, off, size = sections(elf)[".text"]
    lines = ["#! Seam\tlabel\tgroup\toffset\tkind\tguard\tfeature\tscopes\tread_only\tper_frame\tsharing\tnote"]
    for label, at, kind, note in ROWS:
        assert addr <= at and at + 64 <= addr + size, hex(at)
        window = elf[off + at - addr: off + at - addr + 64]
        fields = [f'"{label}"', f'"{GROUP}"', f"{at:#x}", kind, window.hex(), '""', "Scopes::LOBBY_WAITING",
                  "false", "false", "Sharing::None", '"' + note.replace('\\', '\\\\').replace('"', '\\"') + '"']
        lines.append("\t".join(fields))
    open(sys.argv[2], "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
    print("wrote", sys.argv[2], len(ROWS), "rows")


if __name__ == "__main__":
    main()
