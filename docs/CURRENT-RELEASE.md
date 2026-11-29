# Current release

Current release: rc.17

## TrainingRooms 0.2.0-rc.17

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0efe3cf261fcd828bc112098bc06d90bc7a55da2" autoplay muted loop playsinline controls></video>

*Ledge Trap: the CPU now hangs on the ledge you pick.* [Open the clip](media/tut-ledge-trap-hang.mp4)

rc.17 follows rc.16 with clip editor, Ledge Trap and Kirby hat fixes and saved set-ups; it has run in Eden, not yet on a Switch.

| Read | Where |
| --- | --- |
| What changed and what is new | [rc.17 release notes](RELEASE-NOTES.md#release-notes-rc17) |
| What was tested | [Tested](RELEASE-NOTES.md#rc-17-tested) |
| Known limits | [Known limits](RELEASE-NOTES.md#rc-17-known-limits) |

### What you need

| Thing | Upstream | Our fork | What the fork changes |
| --- | --- | --- | --- |
| Switch firmware | [latest](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — | — |
| Atmosphère | [latest](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Atmosphère fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) | Unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — | — |
| Skyline | [latest](https://github.com/skyline-dev/skyline/releases/latest) | none | — |
| ARCropolis | [latest](https://github.com/Raytwo/ARCropolis/releases/latest) | [ARCropolis fork](https://git.syntaxbyexample.com/intpa/ARCropolis) | Rebuilds damaged mod caches and refreshes lookup tables after mod changes. |

Neither libnro_hook nor libparam_hook is needed.

### Install

| Step | What to do |
| --- | --- |
| 1. Open | Close Smash, then open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`. |
| 2. Copy | Put `libtraining_rooms.nro` from the rc.17 download there, replacing the previous copy. |
| 3. Verify | Check the download against `manifest.json` and `SHA256SUMS.txt`, kept on your computer. |
| 4. Remove | Delete `libtraining_modpack.nro`, the old Training Modpack; never install both. |
| 5. Optional | Delete `libnro_hook.nro` and `libparam_hook.nro` unless another mod of yours needs them. |
| Before step 5 | If you use them, first update [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.1.0+frame-repeat.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.1.0+frame-repeat.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2). |
| Update | Replace only `libtraining_rooms.nro`; settings, recordings and set-ups stay in `sd:/ultimate/TrainingRooms/`. |
| Uninstall | Remove only that file and keep the saved data. |

### Which build is mine?

The TrainingRooms menu footer shows the release and build.

### Earlier releases

| Release | Download | Notes |
| --- | --- | --- |
| rc.16 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.16) | [notes](RELEASE-NOTES.md#release-notes-rc16) |
| rc.15 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15) | [notes](RELEASE-NOTES.md#release-notes-rc15) |
| rc.13 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13) | [notes](RELEASE-NOTES.md#release-notes-rc13) |
