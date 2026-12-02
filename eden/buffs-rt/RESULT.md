# buffs-rt Eden proof (2026-12-02): drill starts apply the selected buffs once

## Merged head `611716b6`: (a) PASS, (b) PASS, (c) not exercised, (d) PASS

- **Build:** `p23/buffs-rt` `611716b6` (buffs-astra round 1 merged, plus the author's counter-fix and the `state buff_begin`
  bridge line). Release NRO `3f0903ee…` from Yoga gate `gate-611716b6`. `f1f4a660` changes only the size ceiling.
- **Setup:** XPS, Eden release 5 `2510fc6a…`, full card lineup, muted, stub-on boot.
- **Fixture:** set through `routes:tr_settings`. P1 Hero (four spells), CPU Joker (Arsène), Final Destination, Lobby
  Practice on, Mash out attacker Joker.
- **Read-back:** the bridge's `state buff_begin` and `buff_done entry= kind=` lines with their game frames, the
  `tr.practice` block and stills.

### `brt-611716b6-xps-1` (Down 08:28Z): 10 PASS, 6 FAILED

- Passed:
  - Setup rows: boot, bridge, Training route, fixture.
  - rt-lra: Joker 3227→3229, Hero 3227→3246.
  - rt-tech: Hero once.
  - rt-eggs-off: Hero once.
  - rt-gte: both once.
  - rt-mash: both once.
- **(a) rt-btt-ready PASS** (CPU hidden: Player 1 only).
  - Place targets, then one macro: Plus at macro frame 1, and Up taunt every 8 frames from frame 12.
  - Hero began at 8816 and finished at 8835. The guest reported Ready with zero clock frames at 8829, during the scheduled inputs, then Live at 8842 with six elapsed frames. A native taunt was first observed at 8837. The hidden-CPU run has no native taunt-status observation during the cast.
- rt-btt-ready-cpu FAILED on the row design, not the product.
  - Variant 1 had saved a layout, so Start entered Ready at once.
  - The buffs still applied once each: Hero/Joker begin 9620/9621, done 9639/9623.
  - The row's Plus then opened the native pause menu, and the teardown and the next recoveries lost their bridge
    replies (rt-mid-cast, rt-mash-replace not run; room refused the running BTT; lobby rows not reached).
  - Boot 1 of `76d22682` shows the same pause-menu still: its "BTT teardown" failure has the same cause.
  - Rows fixed: BTT starts through Place targets and checks the phase is `placing`; room gets the idle recovery.

### `brt-611716b6-xps-2` (Down 08:49Z): 9 PASS, 1 FAILED

- **(a) rt-btt-ready-cpu PASS** (CPU shown: both roles).
  - Hero and Joker began at 6290; Joker done 6292, Hero done 6309.
  - The guest recorded Hero's taunt status at 6306, Ready/0 at 6308 and 6313, then Live/1 at 6316.
- **(b) rt-mid-cast PASS.**
  - Try 1 (Load 6 frames after L+R+A): the load came before any direct step began. That is not mid-cast, so the row
    tried again.
  - Try 2 (Load 10 frames after): direct Hero and Joker `buff_begin` at 7835, then `load_request` at 7836, with no
    direct `buff_done` in between.
  - The load's own steps began at 7842/7843 and completed at Joker 7844 / Hero 7862.
  - One `restored` / `save_state loaded` at 7862.
- **(c) rt-mash-replace: not exercised (row FAILED).**
  - Mash out start: Hero and Joker once.
  - Changing the CPU to Mario mid-attempt failed the attempt ("Fighter changed · no grade", `mashout.rs:1170`).
    Mash out did not put Joker back in 90 s, so no new Joker body appeared and no buff was asked. That is correct for
    that path.
  - A real load can rewind this failed attempt to Choose (`mashout.rs:1180–1192`). Load a Mario save with Mario still installed: the latched Joker pick differs from Mario, so Choose installs a new Joker (`1522`). Reload compares it to the previous Joker body and asks CPU only (`1551`). Stable retries skip both roles. The revised row counts casts after the Mario save lands; this recovery sequence has host coverage and has not been flown in Eden.
  - Host tests `reload_buffs_a_same_kind_replacement_once_without_rebuffing_p1` and
    `only_a_fresh_reset_rearms_p1_after_a_confirmed_attacker` cover it.
- room PASS. rt-lobby PASS: the Natural Simon P1 Tech start asked nothing, and the quick reset landed once.
- **(d) rt-lobby-buffed PASS.**
  - In the waiting room ("Waiting…" HUD), the room's Mash out start put Joker in as the practice partner (entry 4).
  - `buff_begin` and `buff_done` entry=4 kind=Joker, exactly once.
  - Still: Simon held by Joker with Arsène out. P1 Simon is Natural and asked nothing.

### Both boots

- Console: 0 `panic|abort|crash|Unmapped`.
- Down: `cleanup_failures=[]`, released=True, 21.1 GB of copies removed each.
- Receipts: `run/brt-611716b6-xps-{1,2}/`.

## Earlier head `76d22682` (before review): superseded

- `brt-76d22682-xps-1` passed rt-lra, rt-tech and rt-eggs-off.
  - Its rt-btt hit the same saved-layout pause menu.
  - Its later "bridge stall" was the teardown cascade above.
- `brt-76d22682-xps-2` passed 9/9: rt-gte, rt-real-load (no pre-load cast observation), rt-mash, room and Natural-only
  rt-lobby.
- Receipts: `run/brt-76d22682-xps-{1,2}/`.
