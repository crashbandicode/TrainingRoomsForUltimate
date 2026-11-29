#!/usr/bin/env python3
"""Write `data/tables/rows_lobby_items.ROWS.tsv` (Phase 2 N11, Lobby Items) from the owned 13.0.5 main ELF.

    python3 -I tools/gen_rows_lobby_items.py <main-13.0.5.elf> <out.tsv>

The rows below are the source of truth for labels, kinds and notes; the guard bytes come from the ELF, and the host test
`native_seams::tests::compared_rows_match_the_owned_elf` re-checks them on every `cargo test`.
"""
import struct
import sys

GROUP = "lobby_items"
ROWS = [
    ("lobby_items.spawn_switch", 0x15D9A80, "SeamKind::Hook { form: HookForm::Inline, placement: Placement::Mid }",
     "Mid-function inline hook on `cbz w8, 0x15da59c`, the item spawner's test of its control's switch byte (`ldrb w8,[c,#0x30]` "
     "at 0x15d9a7c; zero takes the update straight to its epilogue, the native off path). In a qualified waiting scene with Lobby "
     "Items Off the callback sets x8 = 0; elsewhere it leaves the context alone. 8-byte aligned: a far form replaces "
     "0x15d9a80..0x15d9a8c (cbz w8, ldr x8,[x22,#0x550], ldrb w9,[x8,#8], cbz w9; both cbz relocated). No direct branch in .text "
     "targets 0x15d9a84..0x15d9a8c, the function 0x15d99b0..0x15da5c0 has no x16/x17 operand, NZCV is dead here (next reader "
     "b.lt 0x15d9aa0 after subs). Card scan 2026-11-03: no plugin refers to it."),
    ("lobby_items.switch_load", 0x15D9A60, "SeamKind::Relied",
     "The update's manager-state check (`ldr x8,[x19]; ldr w8,[x8,#0xc]; cmp w8,#1`) and the control load the hook relies on: "
     "x19 = ItemManager, c = [[x19+0xa0]], `ldrb w8,[c,#0x30]` just before the hooked cbz."),
    ("lobby_items.spawner_thunk", 0x1358680, "SeamKind::Relied",
     "`adrp x8; ldr x0,[x8,#0x70]; cbz x0; b 0x15d99b0`: the per-frame update table's entry (.rodata 0x3c89390) calls the spawner "
     "with the ItemManager singleton main+0x52c4070, the manager the removal step reads."),
    ("lobby_items.drop_lot", 0x15499B4, "SeamKind::Hook { form: HookForm::Inline, placement: Placement::Mid }",
     "Mid-function inline hook on `tbz w0, #0, 0x15499fc`, the timed item generator's test of the item lottery's verdict "
     "(the generator F = 0x1549930 is reached only indirectly, from a timer; `bl 0x15dc450` at 0x15499b0 draws the lottery; a "
     "win falls through to the creation `bl 0x15beaa0` with w1 = 0x36a at 0x15499c8; 0x15499fc re-arms the timer from the game "
     "RNG either way). The spawner's switch (`lobby_items.spawn_switch`) doesn't gate F: Eden rc6-bg-qp5 (#62) saw F make "
     "every item of a 61 s Off window in Quickplay's waiting area. In a qualified waiting scene with Lobby Items Off the "
     "callback sets x0 = 0, the native's own declined path; elsewhere it leaves the context alone. 4 past an 8-byte "
     "boundary: a far form (nop + 16 bytes) replaces 0x15499b4..0x15499c8 (tbz, relocated; ldr x8,[x20]; ldr x0,[x8]; "
     "mov w1,#0x36a; mov x2,sp). No direct branch in .text targets 0x15499b8..0x15499c8, F has no x16/x17 operand, NZCV is "
     "dead here (the bl before it clobbers the flags; both successors set them with cmp before a read). Card scan "
     "2026-11-09 over the card copies of 2026-11-05 20:24 and 2026-11-03 13:06: no plugin refers to it."),
    ("lobby_items.drop_gate", 0x154997C, "SeamKind::Relied",
     "The timed generator's gates and lottery call that `lobby_items.drop_lot` relies on: `ldr x20,[x20,#0xa0]` (control = "
     "[[ItemManager+0xa0]], the singleton main+0x52c4070 loaded at 0x154994c), `ldrb w8,[x8,#0x8]; cbz w8` (the control's "
     "generator byte; the spawner tests +0x30), the game-state byte main+0x52b8550 (`cmp w8,#2; b.ne` when set), then "
     "`mov x0,sp; stp xzr,xzr,[sp]; bl 0x15dc450` (the item lottery, the spawner's too) and the hooked tbz."),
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
        fields = [f'"{label}"', f'"{GROUP}"', f"{at:#x}", kind, window.hex(), '"practice-stage"', "Scopes::ALL",
                  "false", "true", "Sharing::None", '"' + note.replace('\\', '\\\\').replace('"', '\\"') + '"']
        lines.append("\t".join(fields))
    open(sys.argv[2], "w", encoding="utf-8", newline="\n").write("\n".join(lines) + "\n")
    print("wrote", sys.argv[2], len(ROWS), "rows")


if __name__ == "__main__":
    main()
