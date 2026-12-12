# Getting started
For Smash Ultimate 13.0.5, use the [stable v0.5.8 release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.5.8). The [v0.5.10 pre-release](https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/releases/tag/v0.5.10) is the next candidate. Try one change in Training.

## Requirements

| What you need | Upstream | TrainingRooms option |
| --- | --- | --- |
| Switch firmware | [Latest firmware](https://en-americas-support.nintendo.com/app/answers/detail/a_id/22525) | — |
| Atmosphère | [Latest Atmosphère](https://github.com/Atmosphere-NX/Atmosphere/releases/latest) | [Our fork](https://git.syntaxbyexample.com/intpa/atmosphere-ro-cleanup-p1) unmaps plugin memory when loading fails. |
| Super Smash Bros. Ultimate | 13.0.5 | — |
| Skyline | [Latest Skyline](https://github.com/skyline-dev/skyline/releases/latest) | — |
| ARCropolis | [Latest ARCropolis](https://github.com/Raytwo/ARCropolis/releases/latest) | [v4.1.2-patched.6](https://git.syntaxbyexample.com/intpa/ARCropolis/releases/tag/v4.1.2-patched.6), with [fork changes](../ARCROPOLIS-FORK.md) |
| `libparam_hook.nro` and `libnro_hook.nro` | Optional | TrainingRooms does not require either file. |

<a id="installing"></a>

## Install

Check the [requirements](#requirements) before installing.

| Step | What to do |
| --- | --- |
| 1. Open | Close Smash, then open `sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/`. |
| 2. Verify | Match the downloaded NRO’s SHA-256 to `manifest.json` and `SHA256SUMS.txt` before copying. |
| Receipts | Keep both receipt files on your computer. |
| 3. Copy | Put `libtraining_rooms.nro` from the verified published build there, replacing the previous copy. |
| 4. Remove | Delete Training Modpack’s `libtraining_modpack.nro` before opening Smash. Run only one training plugin. |
| 5. Optional | Delete `libnro_hook.nro` and `libparam_hook.nro` unless another mod of yours needs them. |
| Before step 5 | If you use them, first update [FX Control 0.3.1](https://git.syntaxbyexample.com/intpa/ssbu-fx-control/releases/tag/v0.3.1), [tile cursor 0.2.2](https://git.syntaxbyexample.com/intpa/ssbu-tile-cursor/releases/tag/v0.2.2) and [dispatcher-backoff 0.1.2](https://git.syntaxbyexample.com/intpa/ssbu-dispatcher-backoff/releases/tag/v0.1.2). |
| Update | Replace only `libtraining_rooms.nro`; settings, recordings and set-ups stay in `sd:/ultimate/TrainingRooms/`. |
| Uninstall | Remove only that file and keep the saved data. |

## Your first practice

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/6b580f2c8fed3320fbd6934a9e9bac249315fd2a" autoplay muted loop playsinline controls></video>

*Open the menu, turn a page and return to practice.* [Open the clip](../media/tut-menu-tour.mp4)

| Step | What to do |
|---|---|
| 1. Open Training | Follow the first-practice reminders, then [open the menu](using-the-menu.md#opening-and-closing). |
| 2. Try a tool | [Save a position](save-states.md), [slow a move down](game-speed.md) or [set a CPU response](cpu-behaviour.md). |

### Installation and settings help

| Looking for | Where to look |
|---|---|
| <a id='which-build-you-have'></a>Your build | The TrainingRooms menu footer shows your version, build type and short commit. |
| An install that didn't load | [Check the install line](troubleshooting.md). |
| A particular setting | [Menu pages and guides](../README.md). |
