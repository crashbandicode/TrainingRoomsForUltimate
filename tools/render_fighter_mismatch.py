#!/usr/bin/python3 -I
"""Draw docs/decisions/FM1-fighter-mismatch.png; no game-derived artwork."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import render_decisions as d  # noqa: E402


def main():
    c = d.DCanvas(d.WIDE, 560)
    d.panel(c, 12, 12, 1188, 240, "Fighter Mismatch · clip editor")
    c.text(28, 56, "The macro is for the CPU and plays Kirby's moves. The CPU is Hero.", "s", d.FG)
    c.text(28, 86, "Switch to the recording's fighters? CPU: Kirby · P1: Hero.", "s", d.FG)
    c.text(28, 114, "ZL + R / ZL + L switch later.", "s", d.MUTED)
    for i, label in enumerate(("None", "Just P1", "Just CPU", "Both")):
        x = 28 + i * 292
        c.rect(x, 158, x + 264, 212, fill=d.TILE_HI if i == 0 else d.TILE,
               outline=d.OURS if i == 0 else d.LINE, width=3 if i == 0 else 1, radius=6)
        c.text(x + 132, 173, label, "s", d.FG, "m")
    d.panel(c, 12, 250, 1188, 415, "One role differs")
    c.text(28, 296, "The macro is for the CPU and plays Kirby's moves. The CPU is Hero.", "s", d.FG)
    c.text(28, 326, "Switch the CPU to Kirby? ZL + R switches later.", "s", d.FG)
    for i, label in enumerate(("None", "Just CPU")):
        x = 28 + i * 292
        c.rect(x, 355, x + 264, 402, fill=d.TILE_HI if i == 0 else d.TILE,
               outline=d.OURS if i == 0 else d.LINE, width=3 if i == 0 else 1, radius=6)
        c.text(x + 132, 368, label, "s", d.FG, "m")
    d.panel(c, 12, 425, 1188, 548, "The editor's key line")
    d.lines(c, 28, 470, [
        "Moves show once Player 1 is Hero (ZL + L) and the CPU is Kirby (ZL + R).",
        "Both loads the CPU's exact fighter first, then Player 1 by kind.",
    ], font="s", col=d.FG, step=29)
    c.save("FM1-fighter-mismatch")


if __name__ == "__main__":
    main()
