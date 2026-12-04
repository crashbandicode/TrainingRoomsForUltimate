# Roadmap

Deferred work after 0.2.0-rc.3. Folded from the former `NEXT-VERSION.md` (removed after v0.2.0-rc.1; see that tag)
on 2026-11-05; no item was dropped.

## Done: 0.2.0-rc.6

| Item | Where | State |
| --- | --- | --- |
| Sequence drilling: the sequence bar, the joining link, streak and best in the file | `p23/rc6-seq-drill` | Eden `rc6-seq-diag1` 18/18, `rc6-seq-rel1` 5/5 |
| *+ Save last combo…* at the top of COMBOS (decision SAVE-LAST-COMBO) | `p23/rc6-cov-rec` | Eden `rc6-covrec-diag10` 12/12; a local-wireless room `covrest-pair-y1` |
| The r8 recording pop-up: role and page tabs, counts, CONNECTIONS column, lines, badges, footer | `p23/rc6-cov-rec` | Eden `rc6-covrec-diag10`, `-rel7` 3/3 |
| [Recording, setup restore and editor fixes](#roadmap-1) | `p23/rc6-cov-rec`, `p23/rc6-seq-drill` | Eden `rc6-covrec-diag3` 32/35 then `-diag10`; `rc6-seq-diag1` |
| Hot fighters at Training entry (start-up windows, hats at entry), the group-receipt and back-to-the-original fixes | `p23/rc6-hot-slots` | Eden `rc6-hot-xps3` 21/21; console F6 on the test card |
| [Warm Mii exits and background group builds](#roadmap-2) | `p23/rc6-hot-slots` | [Mii build and cycle measurements](#roadmap-3) |
| A cycle change makes things hot (decision CYCLE-CHANGE-HOT) | `p23/rc6-hot-slots` | [Background-build latency and queued presses](#roadmap-4) |
| [Release unused cycle groups](#roadmap-5) | `p23/rc6-preload-priority` (`06afa00d`) | [Group release and memory reuse measurements](#roadmap-6) |
| A switch's window takes only the fighters that fit in memory (the `hs08b` abort) | `p23/rc6-window-admission` | Eden `wa-79cc-xps-hot` 21/21, no abort; on the candidate `xps-hot` 21/21 (`hs08b-heavy-both`) |
| Lock-order audit: the macro-naming freeze fixed; the stall watchdog (diag) | `p23/rc6-menu-freeze` | [Menu-close stall coverage](#roadmap-7) |
| The waiting room remembers its partners | `p23/rc6-lobby-persist` | Eden `rc6-lp-qp1` 13/13, `rc6-lp-ldn2` 14/14; on the candidate `lp-ldn` 14/14 and `rc6-bg-final1-1261f56c` |
| CPU Level (Off, Lv 1–9) for Training and the waiting room's practice | `p23/rc6-lobby-cpu` | [CPU Level test coverage](#roadmap-8) |
| Lobby Items Off stops the timed drops in Quickplay's waiting area (#62) | `p23/rc6-qp-items` | Eden `rc6-bg-qp7`, `rc6-bg-ldn62`; on the candidate `rc6-bg-final1-1261f56c` (`f1-items62`: Off made 0 items) and `yoga-pair-r2` 17/17 |
| P1 CPU Control in an online match | `p23/rc6-qp-pilot` | [Feature ledger, row 77](FEATURE-LEDGER.md): branch and final Quickplay sessions |
| [CPU seat promotion and portrait fixes](#roadmap-9) | `p23/rc6-cov-rest` | Eden `covrest-10`, `-14`, `covrest-yoga-06` |
| The "Same as ‹name›, nothing new saved" notice (decision MII-SAME-NOTICE) | `p23/rc6-cov-rest` | Eden `covrest-07` |
| [Setup binding, playback momentum and recording start](#roadmap-10) | `p23/rc6-open-fixes` | Eden `rc6-openfix-2` (`of-setup-y`, `of-momentum`), `rc6-openfix-5` (`of-seat-notice`); z-gates clean on both |
| [Recorded Miis and notice plates](#roadmap-11) | `p23/rc6-cov-rest` | Eden `covrest-yoga-04`, `covrest-07`; `rc6-int-smoke2` for the plates |
| No heap in the CPU-as-P1 fallback's hooks | `p23/rc6-integration` `6d6994e` | Eden `rc6-int-smoke2` 11/11 |
| [First rc.5 Eden coverage](#roadmap-12) | the lane branches | [Paired-room and Lobby Items evidence](#roadmap-13) |

<a id="roadmap-1"></a>

**Recording, setup restore and editor fixes**

- Recording fixes: the bound save drives Save, Load and Auto-load; CONNECTIONS; Make combo events; mash; setup restore; Edit placement; Edit and Delete written

<a id="roadmap-2"></a>

**Warm Mii exits and background group builds**

- Group speed (decision GROUP-SPEED): warm exit from a Mii, async Mii build, groups built in the background

<a id="roadmap-3"></a>

**Mii build and cycle measurements**

- Eden `rc6-hot-xps6` 5/5, `rc6-hot-xps8`, `rc6-hot-xps13` 13/14 (the 14th is the fallback allocation, fixed in integration); on the candidate `b04856b2`: Mii groups built in the background, `yoga-i3-mii-r2` 19/19 (the first switch into the Mii warm, every exit warm);
- Pokémon Trainer, Samus and the Ice Climbers pair built beside a live Mii, and Pyra/Mythra in a session that starts on Pokémon Trainer, `yoga-i3-x6-r2` 14/14; sessions that start on Ice Climbers (`surface-i3-ic` `ic-start-loaded`;
- its one failure a first-execution gap) and on Pokémon Trainer (`surface-i3-native4` 14/14), the cross cells (`surface-i3-xc` 11/11), and the Kirby wait and re-arm (`surface-i3-kr` 10/10; in `surface-i3-ptexit2` the CPU entered as Kirby, its group waited and built 15 ms after the CPU's first switch away)

<a id="roadmap-4"></a>

**Background-build latency and queued presses**

- Eden `rc6-hot-xps13`; on the candidate `b04856b2`, the longest pause during the background build after a change is 4 frames (target 4: the Mii build's start, `yoga-i3-cc` `cc-mii-change`), 1–2 in `yoga-i3-mii-r2` and `yoga-i3-x6-r2`; a press during that build is served when it ends (`yoga-i3-press-r2` 6/6, 118 ms after)

<a id="roadmap-5"></a>

**Release unused cycle groups**

- A cycle change takes effect at once: groups that left the cycle free at the next pause, or at once when the new fighters need their room

<a id="roadmap-6"></a>

**Group release and memory reuse measurements**

- Eden `pp-rel-2` 8/8 (`x6-fit`, `x6-cc`); `pp-base-1` reproduced the old wait on `e39479df`; `06afa00d` hands a freed group's memory back once the game has unloaded it, then decides on a group the cycle still uses (`pp-purge-2` 8/8, `pp-purge-4` 9/9); last candidate `72344fd9`: `surface-i3-pf` 9/9 (`x6-cc` settled on the purge, `x6-churn` flat over 10 changes)

<a id="roadmap-7"></a>

**Menu-close stall coverage**

- Eden `ally-hang1` 5/5 (40 menu closes, no stall); it doesn't cover the menu-close freeze (`rc6-qpf1`, below)

<a id="roadmap-8"></a>

**CPU Level test coverage**

- Eden `lc-xps-02`, `lc-xps-04` 6/6; on the candidate `surface-lc` 11/11 (Training) and `rc6-bg-final1-1261f56c` (the waiting room; nothing in the match)

<a id="roadmap-9"></a>

**CPU seat promotion and portrait fixes**

- No. of CPUs seats: the first raise, a Mii seat's configuration, the proof of a promoted seat, the portrait race, the seats after a cycle change

<a id="roadmap-10"></a>

**Setup binding, playback momentum and recording start**

- Open readings (decisions SETUP-Y-BIND, PLAY-MOMENTUM, F9-SEAT-NOTICE): Y on a setup, Play's Momentum, the start save at Record's start, a seat held for memory in the notice

<a id="roadmap-11"></a>

**Recorded Miis and notice plates**

- The exact Mii on a recorded macro (#54), the Replay window's Mii track (#68), the notice plates (#64)

<a id="roadmap-12"></a>

**First rc.5 Eden coverage**

- rc.5 features first proven in Eden: P2 L+R+A and Mii swaps, respawn, intro once, the online flag, the Lobby Items online smoke, the timer capture through sudden death, the Mii editor's interrupt and resume, combos in a local-wireless room

<a id="roadmap-13"></a>

**Paired-room and Lobby Items evidence**

- Eden `covrest-16`, `-04`, `-13`/`-15`, `covrest-pair-02`/`-03`, `rc6-int-vs3`, `covrest-pair-y3`/`-y1`. Lobby Items #62: PASS on the spawner-level proof (`rc6-int-li1` li-02/li-04, `rc6-int-lipair1`; decided 2026-11-08 23:43Z); the game spawns no item in Eden's local-wireless rooms



The [feature ledger](FEATURE-LEDGER.md) records the candidate's tests, and the [rc.6 notes](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/src/commit/0544fa582281c7ab902cb66e373c61c481368a3b/docs/RELEASE-NOTES.md#release-notes-rc6) describe the changes.

The rc.6 investigation saw freezes in `covrest-yoga-05`, `rc6-bg-qp3`, `rc6-qpf1` and `rc6-qpf2`; the [later menu-close fix](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/src/commit/0544fa582281c7ab902cb66e373c61c481368a3b/docs/RELEASE-NOTES.md#release-notes-rc8--a-rare-freeze-as-the-menu-closes) removed a wait on the menu thread.

## Done: 0.2.0-rc.3 (2026-11-05)

| Candidate | Changes beyond rc.2 |
| --- | --- |
| `p23/rc3-candidate` `3c8f5bc` | Frame strip, Change Stage, menu navigation and fighter hitbox discs |
| Comparison | [Differences from the fork](DIFFERENCES-FROM-THE-FORK.md#added-in-rc-3) |

- **Frame strip** (decision INPUT-VIZ, option A): the input display is a strip of the last 60 frames of Player 1 and
  the CPU, with how each follow-up linked and the frame advantage. It replaces the 15-row input log.
- **Change Stage**: a row under Fighters & Stages › Stages that goes to the picked stage when the menu closes, in
  Training and in waiting-room practice. rc.2's Direct stage pick, which did nothing, works again.
- **Menu navigation**: ZL + Up/Down jumps sections; the menu reopens where it was closed; ZR no longer resets a page
  (decision SETTINGS-PERSIST), and each page ends with a confirmed *Reset page to defaults*.
- **Own hitbox discs** (decision HB-OWN-ORBS, option 1): rc.3 drew fighter spheres as discs but left projectiles to
  the game's effect spheres. The discs trailed the camera by one to two frames during pans in that build.

## Done: 0.2.0-rc.2 (2026-11-05)

| Decision date | Changes beyond rc.1 |
| --- | --- |
| 2026-11-05 | Pause during helper loading, Solo Popo marks and bounded Kirby hat requests |
| Code and comparison | `p23/rc2-pause-helper` `9b28ca0`; [Differences from the fork](DIFFERENCES-FROM-THE-FORK.md#added-in-rc-2) |

- **Pause while a helper fighter loads** (decision PAUSE-HELPER, option a): when the pause opens while a preloaded
  helper entry has no actor yet, the entry is retired through the game's single-slot retire, creation waits until the
  pause exits, and the helper is created again. In rc.1 this case made the game write through a null pointer on Eden.
- **Solo Popo marks** (decision SOLO-S-PLACEMENT): the marks sit on the icon's lower corners, never over the name.
- **Kirby hat requests end** (decision HAT-REQUEST-END, option A): a request ages every game frame and always ends,
  and a role that stops being Kirby ends its request.

## Deferred (operator decision 2026-11-03)

| Work deferred at rc.1 | Later outcome |
| --- | --- |
| F9 helper promotion, fixed-seat ownership, hat/item cutover | [Fixed CPU seats and helper promotion](#roadmap-14) |
| Hurtboxes (HB1) | Deferred at rc.1; see [Hitbox Visualization](menu/display-and-controls.md#on-screen) for the supported layers. |
| Ten hot fighters plus five separate hot hats | [Separate fighter and hat budgets](#roadmap-15) |
| Saved/replay Mii bust provider (Q15) | No new provider or hook; the native saved-Mii selection stays. |
| Frame/status text backgrounds (UI22) | [Notice and frame-strip backgrounds](#roadmap-16) |
| Further latency work (F6) | [Console switch latency](#roadmap-17) |
| Hitbox sphere replacement | Fighter discs in rc.3; [projectile hitboxes](TECHNICAL.md#hitboxes-and-grab-boxes) followed in rc.13. |
| Remaining feature/edge-case inventory | Kept for later planning. |

<a id="roadmap-14"></a>

**Fixed CPU seats and helper promotion**

- Done in rc.5 (`p23/f9`): fixed CPU seats, slow mode on live entries, hat and item cutover, and the option-1 same-close raise from 1 to 3.

<a id="roadmap-15"></a>

**Separate fighter and hat budgets**

- Done in rc.5 (`p23/hot-slots`): ten hot fighters and five hot hats, hats off the fighter budget. No separate 15-body feature.

<a id="roadmap-16"></a>

**Notice and frame-strip backgrounds**

- Done in rc.5: a dark plate behind each notice text (header, short body, long body). The input-log plates stay reverted. The frame strip keeps its own backdrop.

<a id="roadmap-17"></a>

**Console switch latency**

- rc.6, console test of 2026-11-08 (release `1e6c6a0e`): Player 1's first switch 53 ms and hats 7–23 ms, the first included, with no hitch. The slow group switches it found became the rc.6 group-speed work (decision GROUP-SPEED).



The release criterion was M5q parity plus the new UI and clean MIT provenance; the deferred list was not an RC gate.

**Timer-recording truncation: fixed 2026-11-05** (`p23/timer-recording`; `docs/DECISIONS.md` DEFERRED-LIST item 7).
This reverses the earlier note that called it an observed limitation with no established M5q equivalence.

- **The bug:** a timer match that went to sudden death saved its live replay capture cut at the end of regular time,
  marked truncated (Eden p4c-03: native counter 4449, both tracks 3600 frames).
- **The cause:**
  - Fighters are sampled only during READY…GO play. From TIME! to the sudden-death GO, the native recorder keeps
    counting with no sample.
  - The capture worker sealed every track at the first gap.
- **It is inherited:** M5q's `live_capture.rs` gap rule and `live_replay.rs` `is_ready_go` gate are the same code.
- **The fix:**
  - A gap during which every fighter stopped together is now a `CaptureBreak`, which keeps the true counters. The
    capture continues through sudden death, complete.
  - The `.smd` timeline marks it with a global `Gap` event, and the editor cache keeps the break.
  - The clip editor refuses a selection that crosses it.
- **Still sealed:** a gap while another fighter played, a backwards counter, a lone track, an invalid sample, and more
  than 16 breaks. (The input-log contrast went with the input log in rc.3.)

The named-macro library and preview extensions (F8 design C) are done in rc.5 (`p23/replay-window`: Setup library,
Edit placement, Replay window, and a named macro recorded on another fighter with Switch/Keep). The state-destructor
alternative was dropped by the operator.

## Deferred list of 2026-11-05 and its outcomes

| Deferred list, in priority order | Outcome |
| --- | --- |
| First: combo fighter switch | rc.5 `p23/combo-switch` added the named-macro Switch/Keep prompt for the combo's recorded fighter. |
| Decision record | `docs/DECISIONS.md` DEFERRED-LIST on `review/menu-proposal` `6d19902` |

- Lobby Items (N11): now in rc.5 (`p23/lobby-items`, primary order 2026-11-05 18:58Z); see the N11 section below.
- Ten hot fighters plus five hot hats (five while one CPU; operator decision HOT-SLOTS-CEILING): done in rc.5
  (`p23/hot-slots`). Preloading starts on entering Training. Its Eden rows first ran in rc.6 (`rc6-hot-xps3`), which
  fixed the hats at entry and the group exchanges from a start-up window; the first switch on the console is in the
  F6 row above.
- Replay/saved-Mii busts (Q15): not built; the Mii rows stay text (operator 2026-11-05; the game makes a Mii picture
  only through its live selector).
- Backgrounds behind the plugin's notices and status texts (UI22): done in rc.5. A dark plate sits behind each notice text. The frame strip keeps its own backdrop.
- Timer-recording truncation: fixed in rc.5 (`p23/timer-recording`). See the section above.
- F9 helper promotion, fixed seats and the hat/item cutover: done in rc.5 (`p23/f9`).

## Phase 2 N11: Lobby Items (operator order)

| Lobby Items in TrainingRooms | Decision |
| --- | --- |
| Menu location | Fighters & Stages › Stages, after Stage Hazards |
| Default | On (native behaviour); saved like other settings |

- Off stops waiting-room practice item spawning at the native scene rule and removes an existing item once through the native removal; no per-frame sweep.
- Training, character select and online matches are untouched.
- Acceptance: host tests for policy, scene, persistence and import; 64-byte guards; zero hook allocations; one Eden batch (Off no-spawn window, existing-item removal, On spawn return, zero Unmapped, both consoles `desync_seen` 0 in an online smoke with the row Off).

**Implemented 2026-11-05 (`p23/lobby-items`) and shipped in 0.2.0-rc.5. The rc.5 plan grouped its Eden rows in one session.**

- **Spawning:** one inline hook on the item spawner's own switch test (`main+0x15d9a80`, the `cbz` after
  `ldrb w8,[c,#0x30]`). In a qualified waiting scene with the row Off, the native takes its own off path; elsewhere the
  hook leaves everything alone. Nothing is written to the game, so nothing needs restoring.
- **Timed drops (#62, rc.6):** the waiting room has a second source, a timer-driven generator (`main+0x1549930`) that
  the spawner's switch doesn't gate; Eden `rc6-bg-qp5` saw it make every item of a 61 s Off window in Quickplay's
  waiting area. A second inline hook, on its lottery test (`main+0x15499b4`, `tbz w0,#0`), hands it a lost lottery under
  the same rule, so it re-arms its timer and makes nothing (`artifacts/phase23/DESIGN-RC6-62-QP-ITEMS.md`).
- **Existing items:** removed once per Off edge through `ItemManager::remove_item_from_id`, from Player 1's frame, and
  only after the practice ItemGate allows it.
- **Code:** the policy is in `src/model/lobby_items.rs`, the runtime in `src/runtime/lobby/lobby_items.rs`, and the
  seam rows in `rows_lobby_items.rs` (`tools/gen_rows_lobby_items.py`).
- **Design and static facts:** the P-N11 section of the lane report.
