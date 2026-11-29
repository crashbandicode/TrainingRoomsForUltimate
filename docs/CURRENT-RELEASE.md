# Current release

Current release: rc.17

## TrainingRooms 0.2.0-rc.17 (Eden test PENDING)

TrainingRooms 0.2.0-rc.17 is the build after rc.16 for players editing replays and practising at the ledge. Release date: **PENDING**. It has not been tested on a Switch yet.

**PENDING** marks every line not yet shown in Eden. Every “yes” below was shown with all mods on, on the shipped build `aa6a5ad0` or on one of the three candidates before it; the [release notes](RELEASE-NOTES.md#release-notes-rc17) name the boots and say which. Between the candidates and the shipped build no line changed in Ledge Trap, the Kirby hats or the saving and loading of set-ups.

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

TrainingRooms needs neither libnro_hook nor libparam_hook.

### Install

1. Close Smash. Open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`.
2. Copy `libtraining_rooms.nro` from the rc.17 download into that folder, replacing the previous copy.
3. Keep `manifest.json` and `SHA256SUMS.txt` on your computer to verify the download; keep settings and recordings in `sd:/ultimate/TrainingRooms/`.
4. Remove `libtraining_modpack.nro` (the old Training Modpack) if present. Never install both.
5. Optional: delete `libnro_hook.nro`. If you use FX Control, the tile cursor or dispatcher-backoff, first update them to [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.1.0+frame-repeat.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.1.0+frame-repeat.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2), which no longer ask for it.

Keep `libnro_hook.nro` or `libparam_hook.nro` only if another mod of yours needs it.

To update, replace only `libtraining_rooms.nro`. To uninstall, remove only that file and keep saved data. Saved set-ups stay on the card.

### What's new since rc.16

| Change | Read more |
| --- | --- |
| See the clip editor again after switching fighters from its question | [What changed](RELEASE-NOTES.md#release-notes-rc17--changes) |
| Answer None, Just P1, Just CPU or Both to the clip editor's fighter question | [Guide](guide/recording.md#fighter-mismatch) |
| Scrub without the other fighter staying yellow | [What changed](RELEASE-NOTES.md#release-notes-rc17--changes) |
| Start Ledge Trap with the CPU hanging on the ledge, on either side | [Guide](guide/ledge-trap.md) |
| Load a Falco, Mr. Game & Watch, Wii Fit Trainer, Steve or Kazuya hat at Ready Hats 0 | [What changed](RELEASE-NOTES.md#release-notes-rc17--changes) |
| Save and load named set-ups in Guard the Edge, Juggler and Ledge Trap | [Guide](guide/saved-setups.md) |
| Make a set-up from a replay frame, and step through scenario marks | [Guide](guide/saved-setups.md#make-a-set-up-from-a-replay) |

### Tested on

| Feature | Hardware (Switch) | Eden |
| --- | --- | --- |
| The clip editor after a fighter switch | no | yes, after Just CPU, on the third candidate |
| None, Just P1, Just CPU, Both | no | Just CPU: yes; the other three **PENDING** |
| Scrubbing no longer leaves a yellow body | no | **PENDING** |
| Ledge Trap: the CPU hangs on the ledge | no | yes: both ledges of Final Destination, on the third candidate; a waiting room by stills, on a candidate |
| Ledge Trap: the other side | no | yes: left to right on Final Destination |
| First Kirby hat at Ready Hats 0 | no | yes: Falco; the other four hats **PENDING** |
| Saved set-ups: save, Load then Start | no | yes, in Guard the Edge, Juggler and Ledge Trap |
| Saved set-ups: a load on another floor is refused | no | yes, with a file edited to name another floor |
| Saved set-ups: rename, duplicate, delete | no | **PENDING** |
| A set-up from a replay frame | no | yes, on the third candidate: made at an Off stage mark, then Load and Start. The refusal drawn once: not yet seen in Eden; checked by host tests |
| Scenario marks, Plus and Minus | no | yes, on the third candidate: all three kinds; each press steps one mark |
| The strip says why a replay has no scenario marks; Make macro… that cannot run says why at once | no | yes, on the shipped build less its last fix; carried by diff |
| Buffs on load: a CPU Joker with Arsène, and eight more buff kinds, act after a load | no | yes, on the shipped file |
| Recordings made in rc.17 store their stage | no | not yet seen in Eden; checked by host tests |

“No” means a passing run is unconfirmed for this release. What each part showed on its own branch is in the [release notes](RELEASE-NOTES.md#release-notes-rc17).

### Known limits

- A freeze seen once on rc.16 in Eden is not fixed: Player 1 swapped from a Kirby with the Sheik hat to Mario. No cause is known.
- Ledge Trap was run on Final Destination and Battlefield only, with Mario.
- A saved set-up loads only on the floor it was made on. A stage whose floor moves can fail that match.
- A replay keeps no percent, so a set-up made from a frame takes the game's CPU percent.
- A recording made before rc.17 does not store its stage. Recordings from stages with the same main floor, such as Battlefield and Final Destination, are not told apart. Recordings made in rc.17 store their stage; that is checked by host tests and not yet seen in Eden.
- When scrubbing a recording without pose data, you see only the fighters’ recorded positions. [Practice restrictions](RESTRICTIONS.md).

## Which build is mine?

The TrainingRooms menu footer shows the release and build.

## Earlier releases

[rc.16 release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.16) · [release notes](RELEASE-NOTES.md#release-notes-rc16)

[rc.15 release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15) · [release notes](RELEASE-NOTES.md#release-notes-rc15)

[rc.13 release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13) · [release notes](RELEASE-NOTES.md#release-notes-rc13)

## Release notes

[Release notes](RELEASE-NOTES.md#release-notes-rc17)
