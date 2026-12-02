# Current release

Current release: v0.2.0

## TrainingRooms 0.2.0

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/0efe3cf261fcd828bc112098bc06d90bc7a55da2" autoplay muted loop playsinline controls></video>

*Ledge Trap: the CPU now hangs on the ledge you pick.* [Open the clip](media/tut-ledge-trap-hang.mp4)

v0.2.0 is rc.17 with a frame strip scrollback fix and new guides; it has run in Eden only.

| Part of the release | State |
| --- | --- |
| Everything in rc.17 | In, unchanged |
| The scrollback fix: the time label no longer runs away while you move | Merged, gated and run in Eden |
| Tested on a Switch | Nothing yet |
| New guides and clips | In the README and the guides |

| Read | Where |
| --- | --- |
| Download | [v0.2.0 release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0) |
| What changed and what is new | [v0.2.0 release notes](RELEASE-NOTES.md#release-notes-v020) |
| What was tested | [Tested](RELEASE-NOTES.md#v0-2-0-tested) |
| Known limits | [Known limits](RELEASE-NOTES.md#v0-2-0-known-limits) |

### What you need

See the [dependencies and upstream links](RELEASE-NOTES.md#v0-2-0-what-you-need).

### Install

| Step | What to do |
| --- | --- |
| 1. Open | Close Smash, then open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`. |
| 2. Copy | Put `libtraining_rooms.nro` from the v0.2.0 download there, replacing the previous copy. |
| 3. Verify | Check the download against `manifest.json` and `SHA256SUMS.txt`, kept on your computer. |
| 4. Remove | Delete `libtraining_modpack.nro`, the old Training Modpack; never install both. |
| 5. Optional | Delete `libnro_hook.nro` and `libparam_hook.nro` unless another mod of yours needs them. |
| Before step 5 | If you use them, first update [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.2.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.2.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2). |
| Update | Replace only `libtraining_rooms.nro`; settings, recordings and set-ups stay in `sd:/ultimate/TrainingRooms/`. |
| Uninstall | Remove only that file and keep the saved data. |

### Which build is mine?

The TrainingRooms menu footer shows the release and build: `0.2.0 · release` and the commit.

### Earlier releases

| Release | Download | Notes |
| --- | --- | --- |
| rc.17 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.17) | [notes](RELEASE-NOTES.md#release-notes-rc17) |
| rc.16 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.16) | [notes](RELEASE-NOTES.md#release-notes-rc16) |
| rc.15 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15) | [notes](RELEASE-NOTES.md#release-notes-rc15) |
| rc.13 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13) | [notes](RELEASE-NOTES.md#release-notes-rc13) |
