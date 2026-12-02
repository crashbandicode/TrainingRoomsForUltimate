# Current release

Current release: v0.3.0

## TrainingRooms 0.3.0

<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/be5af3cbd9b438fe261c0cd4877c5b64a5fd0995" autoplay muted loop playsinline controls></video>

*Earlier build: a load summons Arsène for Joker.* [Open the clip](media/rc11-buffs-on-load.mp4)

| Part of the build | Status |
| --- | --- |
| [Character buffs](menu/saves.md#character-buffs) | Select Player and CPU settings on fighter cards over the roster. |
| Changes | [v0.3.0 release notes](RELEASE-NOTES.md#release-notes-v030) |
| Public downloads | [Published releases](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases) |
| Switch verification | Pending for v0.3.0. |

### What you need

See the [dependencies and upstream links](RELEASE-NOTES.md#v0-2-0-what-you-need).

### Install

| Step | What to do |
| --- | --- |
| 1. Open | Close Smash, then open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`. |
| 2. Copy | Put `libtraining_rooms.nro` from the verified v0.3.0 build there, replacing the previous copy. |
| 3. Verify | Match the NRO's SHA-256 to the build receipt before copying. |
| 4. Remove | Delete `libtraining_modpack.nro`, the old Training Modpack; never install both. |
| 5. Optional | Delete `libnro_hook.nro` and `libparam_hook.nro` unless another mod of yours needs them. |
| Before step 5 | If you use them, first update [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.2.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.2.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2). |
| Update | Replace only `libtraining_rooms.nro`; settings, recordings and set-ups stay in `sd:/ultimate/TrainingRooms/`. |
| Uninstall | Remove only that file and keep the saved data. |

### Which build is mine?

The TrainingRooms menu footer shows the release and build: `0.3.0 · release` and the commit.

### Earlier releases

| Release | Download | Notes |
| --- | --- | --- |
| v0.2.0 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0) | [notes](RELEASE-NOTES.md#release-notes-v020) |
| rc.17 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.17) | [notes](RELEASE-NOTES.md#release-notes-rc17) |
| rc.16 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.16) | [notes](RELEASE-NOTES.md#release-notes-rc16) |
| rc.15 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.15) | [notes](RELEASE-NOTES.md#release-notes-rc15) |
| rc.13 | [release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.2.0-rc.13) | [notes](RELEASE-NOTES.md#release-notes-rc13) |
