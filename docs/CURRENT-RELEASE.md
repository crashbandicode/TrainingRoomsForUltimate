# Current release

Current release: v0.4.0

## TrainingRooms v0.4.0 · December 3, 2026

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f0deb75561a23a45d91cc03c9990bfd2b5804bb6" autoplay muted loop playsinline controls></video>

*Player 1 chooses a jab hitbox and steps to Thunder.* [Open the clip](media/break-the-targets-trace-selector.mp4)

[Download TrainingRooms v0.4.0](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.4.0).

### What changed

| Change | What you can do |
| --- | --- |
| [Chosen hitboxes](guide/break-the-targets.md) | Choose the exact hits that break a target. |
| Hitbox recording | Record Player 1, step through a move and save its chosen hits with the course. |
| Per-target practice | Assign hits by number, flash wrong hits and track precision. |
| [Fighter forms](menu/fighters-and-stages.md#fighter-forms) | Pick from ten tiles in Training or waiting rooms. Cycles and saves keep your choices. |
| December 3 update | The file now includes Villager’s boy and girl forms. |
| [Eggs-ercise](guide/eggs-ercise.md) | The lock-on helper stays inside the pictured disc as it crosses a platform. |

The [unpublished v0.3.0 changes](RELEASE-NOTES.md#release-notes-v030) are included.

### What you need

See the [dependencies and upstream links](RELEASE-NOTES.md#v0-2-0-what-you-need).

### Install

| Step | What to do |
| --- | --- |
| 1. Open | Close Smash, then open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`. |
| 2. Verify | Match the downloaded NRO’s SHA-256 to `manifest.json` and `SHA256SUMS.txt` before copying. |
| Receipts | Keep both receipt files on your computer. |
| 3. Copy | Put `libtraining_rooms.nro` from the verified published build there, replacing the previous copy. |
| 4. Remove | Delete `libtraining_modpack.nro`, the old Training Modpack; never install both. |
| 5. Optional | Delete `libnro_hook.nro` and `libparam_hook.nro` unless another mod of yours needs them. |
| Before step 5 | If you use them, first update [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.2.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.2.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2). |
| Update | Replace only `libtraining_rooms.nro`; settings, recordings and set-ups stay in `sd:/ultimate/TrainingRooms/`. |
| Uninstall | Remove only that file and keep the saved data. |

<a id="v0-4-0-tested"></a>

### Tested

The developer played the original December 3 build (`2a8eeffc`) on a Nintendo Switch and reported that its new features work.

| Check | Result | Evidence under `artifacts/phase23/btt-hitbox/` |
| --- | --- | --- |
| Hardware scope | No per-feature hardware results and no hardware report for the updated file. | — |
| Host tests | 3,869 passed, 0 failed, 4 ignored | `form-variants/gate-2a8eeffcd/` |
| Eden form checks | All 24 groups across the seven added fighters loaded on Player or CPU. | `form-variants/ACCEPTANCE.md` |
| Form display | Bodies and HUD matched the selected costumes. | — |
| Eden release smoke | Training loaded Erdrick and Alph. The waiting-room CPU loaded Alex. | `form-variants/exact-release-smoke/RUN.md` |
| Updated file | 3,869 host tests passed, four ignored. | `villager-row/gate-3780adb02/` |
| Villager in Eden | X wrapped, both forms loaded with matching HUD, and a numbered save restored Girl. | `villager-row/RUN.md` |
| Updated release smoke (Eden) | Training loaded Girl and Alph. Waiting-room practice loaded the CPU portrait. | `villager-row/RUN.md` |
| Full-card smoke boots | Both files’ checks reached Training and the waiting room and verified the footer. | — |

<a id="which-build-is-mine"></a>

### File

| Item | Value |
| --- | --- |
| File | `libtraining_rooms.nro` (5,726,208 bytes) |
| TrainingRooms menu footer | `0.4.0 · release 3780adb0` |
| SHA-256 | `23330b6b4a14342ecc13467e75a13cda00b2360ba4b234f64f87b82becd8ad0f` |
| Source commit | `3780adb025f56b25c77051d052bb56b05cf08306` |
| Original December 3 file | Footer `0.4.0 · release 2a8eeffc`, SHA-256 `2de4e6e4d6f7e54248461f4f2afd7762176d12d01e5e9bb873a7fd424cc64e43` |

### Known limits

| Area | Limit |
| --- | --- |
| Online | Static audit (`ONLINE-AUDIT-040.md`) and Eden only. No two-console online test. |
| Alternate voices | Read back from the game on muted Eden guests, without a listening check. |
| Waiting room, Lobby Practice On | Preloads 159 small fighter icons instead of 103 (about 1.15 MB more). |
| Icon memory | The console memory cost was not measured. |
| [Hitbox traces](guide/break-the-targets.md#choose-which-hitbox-breaks-a-target) | Mid-move traces count from the first observed write. Record again to inspect moves next session. |
| Earlier releases | The [v0.2.0 limits](RELEASE-NOTES.md#v0-2-0-known-limits) still apply. |

### Earlier releases

| Release | Download | Notes |
| --- | --- | --- |
| v0.2.0 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0) | [notes](RELEASE-NOTES.md#release-notes-v020) |
| rc.17 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.17) | [notes](RELEASE-NOTES.md#release-notes-rc17) |
| rc.16 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.16) | [notes](RELEASE-NOTES.md#release-notes-rc16) |
| rc.15 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15) | [notes](RELEASE-NOTES.md#release-notes-rc15) |
| rc.13 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13) | [notes](RELEASE-NOTES.md#release-notes-rc13) |
