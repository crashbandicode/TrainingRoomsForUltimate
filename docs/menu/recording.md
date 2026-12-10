# Recording

From CPU, press R twice for recordings, combos and playback options ([Recording guide](../guide/recording.md)).

## The page and its pop-up

![The same saves and macros in both views, with RECORDINGS on the page only](../diagrams/recording-page-popup.png)<br>
*The page also opens match recordings.*

Open the library during practice with your [Recording pop-up chord](display-and-controls.md#button-chords).

| Key | On the page | In the pop-up |
| --- | --- | --- |
| <a id="the-recording-pop-up"></a>A | Opens the file's own screen. | Acts at once: binds a save, sets a macro active, picks the drill. |
| X | In MACROS, cycles Loop. On an input drill with a take, previews it. | Cycles Loop in MACROS, opens placement on a save, or previews a drill's take. |
| ZR | Switches between the Player view and the CPU view. | Switches the side that Record records. |
| B | Backs out of a file or sublist first. | Backs out of DRILLS first; closing the pop-up doesn't reach your fighter. |

## Save states & Macros

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d453edf50f07ca8179086134451c81dedd5b2cec" autoplay muted loop playsinline controls></video>

*P1 left, CPU right: record, then play. rc.17, 2026-12-01.* [Open the clip](../media/tut-record-play-p1-cpu.mp4)

Press A on a save, macro or chain for its [file controls](../guide/recording.md#a-file-s-own-screen).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| <a id="recordings"></a>RECORDINGS > | Vault and saved captures | Play one back, or make a macro, a combo or a drill from it. |
| <a id="a-file-s-own-screen"></a>Bind to Save / Load | On, Off | Save writes here; Load uses it unless a [named setup](saves.md#setup-library) is selected. |
| Change placement | On saves and files with a start save | Move the saved fighters before playback. [Clip](../media/tut-macro-change-placement.mp4) [Close-up](../media/tut-macro-change-placement-zoom.mp4) *rc.17, 2026-12-01* |
| Start save | On, Off | On: both fighters warp to its start save once, before playing. [Clip](../media/tut-macro-start-save.mp4) *rc.17, 2026-12-01* |
| Momentum | **Keep recorded speed**, Start at rest | Speed at the first input; shows on airborne starts. [Clip](../media/tut-macro-momentum.mp4) *rc.17, 2026-12-01* |
| Offset | Only on macros with an old offset | A clears the offset from the start position. |
| Set active | On, Off | On: this view's Play chord plays it. [Clip](../media/tut-macro-set-active.mp4) *rc.17, 2026-12-01* |
| <a id="playback-slot"></a>Playback slot | None, Slot 1 to 5 | A CPU on this slot plays it (600 frames maximum). <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/ab8a4b878efc7e0ec1c478d341363c496595aef8" autoplay muted loop playsinline controls></video> [Open the clip](../media/tut-macro-playback-slot.mp4) *rc.17, 2026-12-01* |
| Trim | Start, End, Both, Off | Playback skips neutral frames at those ends; inputs stay unchanged. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/23b19cf5639b48ec3a5b9d0ca21be625cf2768c2" autoplay muted loop playsinline controls></video> [Open the clip](../media/tut-macro-trim.mp4) *rc.17, 2026-12-01* |
| Crop | Opens the clip editor | Saves a shorter copy; the original stays ([Crop](../guide/recording.md#crop)). [Clip](../media/tut-macro-crop.mp4) *rc.17, 2026-12-01* |
| Make combo | Plays once on Player 1 | [What the take can save](../guide/recording.md#practise-a-combo-or-input-drill). [Clip](../media/tut-macro-make-combo.mp4) *rc.17, 2026-12-01* |
| + New chain, Edit chain | Opens the numbered picker | [Put macros in playback order](../guide/recording.md#chains). |
| Duplicate, Rename, Delete | | Delete removes the file without asking. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/a1ceecd505819565c610fa1fc8e6ae00aadadd08" autoplay muted loop playsinline controls></video> [Open the clip](../media/rc13-save-duplicate-delete.mp4) [Rename](../media/tut-macro-rename.mp4) [Delete](../media/tut-macro-delete.mp4) *rc.17, 2026-12-01* |

## Combos & Sequences

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f0622590d952feb4fe7667af2784ac0390a2bd3c" autoplay muted loop playsinline controls></video>

*Drill: no contact. Combo: up tilts hit. rc.17, 2026-12-01.* [Open the clip](../media/tut-combo-vs-drill.mp4)

<a id="combos"></a>

In Player view, the Combo helper grades combos, input drills and sequences ([Combos](../guide/recording.md#combos)).

| Setting | Values | What it does |
| --- | --- | --- |
| + Save last combo… | | Keeps the frame strip's last combo and makes it the drill. |
| Made from | A made combo | Names the macro it came from. |
| <a id="input-drills"></a>DRILLS > + Record drill… | | Arms a hitless P1 take. Record starts/stops. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/558d3c4e3acec6d629eea48e64de32b01139b4f9" autoplay muted loop playsinline controls></video><br> *Record, run, 1/1. v0.4.1, 2026-12-04.*<br> [Open the clip](../media/tut-input-drill-record.mp4) |
| + New sequence | Opens the numbered picker | Combos drilled one after another. |
| Edit combos | A sequence | Reorders its combos. |
| Drill, Drill sequence | A selects | Makes this the file the helper grades. |
| Crop a combo | Opens the clip editor | Move the end handle by whole links and save the shorter combo. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2b719846dc4c6636a9c06b9137d670ca805cb683" autoplay muted loop playsinline controls></video> [Clip](../media/tut-crop-combo-links.mp4) |
| Crop a drill | Opens the clip editor | Set the start and end on whole steps. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f4b3b9315f6ff0cd1b97d7c7307503e8bea101be" autoplay muted loop playsinline controls></video> [Open the clip](../media/rc15-input-drill.mp4) |
| X on an input drill | A recorded take is required | Previews it on Player 1; B or X stops. |

## Replays

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/b67b716bf891e2b0ddbb9582cad378a843a3f770" autoplay muted loop playsinline controls></video>

*Scrub, then L and R set In and Out. rc.17, 2026-12-01.* [Open the clip](../media/tut-replay-scrub.mp4)

[Edit a capture](../guide/recording.md#crop), [drill it](../guide/recording-in-depth.md) or [place fighters](../guide/recording.md#change-placement-and-the-replay-window).

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| <a id="ask-before-switching-fighter"></a>Ask before switching fighter | **On**, Off | On: a file from another fighter asks first. Off: yours stays. |
| The question on a clip | Four choices | [None](../media/tut-fq-none.mp4), [Just P1](../media/tut-fq-just-p1.mp4), [Just CPU](../media/tut-fq-just-cpu.mp4), [Both](../media/tut-fq-both.mp4) |
| <a id="change-placement"></a>Change placement | Opens the placement picker | Places both fighters of the active macro's start save. |
| <a id="replay-window"></a>Replay window | Opens the capture list | Opens a capture in the [clip editor](#clip-editor-keys). <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/4f075e4b98e26812c7ac8e91753dbbd8497843a4" autoplay muted loop playsinline controls></video> [Clip](../media/tut-replay-window-open.mp4) |
| <a id="replay-capture"></a>Replay capture | On, Off | On: saving a replay also captures its inputs. The choice is saved. |
| A replay's own screen | Inputs from, Plays on, Play back | Also Make macro…, Make combo…, Make drill… and Delete. |

## Clip editor keys

![The clip editor's strip with twelve numbered labels](../diagrams/clip-editor-legend.svg)<br>
*The clip editor's strip, labelled.* [Open the full-size legend](../diagrams/clip-editor-legend.svg)

| Key | What it does |
| --- | --- |
| Left / Right | Moves the playhead or selected handle; hold for speed. |
| L, R | Select In or Out; after browsing, set it here. |
| Y | Nearest move, or snaps the selected handle. |
| X, A, B | Preview (X or B stops), save a copy, close. |
| ZR | A tap: playback on Player 1 or CPU. |
| D-pad Up/Down | Two-fighter capture: whose inputs you keep. [Clip](../media/tut-replay-choose-side.mp4) *rc.17, 2026-12-01* |
| <a id="fighter-toggle"></a>ZL+L, ZL+R | Recorded fighter on [Player 1](../media/tut-toggle-p1.mp4) or [CPU](../media/tut-toggle-cpu.mp4). **B cancels** a queued switch; most start instantly. |
| <a id="scenario-marks"></a>Plus / Minus | Replays: next or previous [scenario mark](../guide/recording.md#scenario-marks), wrapping. [Clip](../media/tut-scenario-marks.mp4) [Close-up](../media/tut-scenario-marks-zoom.mp4) *rc.17, 2026-12-01* |
| <a id="drill-set-up"></a>ZL/ZR+A (GameCube: Z+A) | Replays: [drill set-up](../guide/saved-setups.md#make-a-set-up-from-a-replay) from this frame. [Clip](../media/tut-ledge-trap-from-replay.mp4) *rc.17, 2026-12-01* |
| <a id="moves-while-you-scrub-preview-build"></a>Scrubbing | In starts at the target's spot; [poses](../media/tut-clip-scrub-home.mp4) need matching fighters. |

## Options

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/829ab86fab9e87d68d6d1bc6ded3dac0d899ab53" autoplay muted loop playsinline controls></video>
*Loop at 3 plays the macro three times.* [Open the clip](../media/rc12-loop.mp4)

Playback and grading settings.

| Setting | Values (default in bold) | What it does |
| --- | --- | --- |
| <a id="trim-trailing-neutral"></a>Trim trailing neutral | Start, **End**, Both, Off | Removes idle frames from those sides of a new take. |
| <a id="place-fighters-before-record"></a>Place fighters before Record | On, **Off** | On: Record first opens the placement picker. |
| <a id="hitstun-timing"></a>Hitstun timing | **As Hitstun Ends**, As Hitstop Ends, As Hitstop Begins | When playback starts after the CPU is hit. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f95fd1f01a2c4ca556d212d6a7a5c16e664448a4" autoplay muted loop playsinline controls></video> [Clip](../media/tut-hitstun-timing-three.mp4) |
| <a id="mash-interrupts-playback"></a>Mash interrupts playback | **On**, Off | On: Mash stops CPU playback, except during [Parry practice](../guide/parry-practice.md). <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/2af5cb699f793423755a53b4f52cef141cc6d29c" autoplay muted loop playsinline controls></video> [Open the clip](../media/rc11-mash-interrupts.mp4) |
| <a id="loop"></a>Loop | ∞, **1**, 2, 3, 5, 10 | How many times the active macro plays. X cycles it in MACROS. |
| <a id="settings-override-playback"></a>Settings override playback | On, **Off** | Off: playback wins over the DI, SDI, air-dodge, tech and throw settings. |
| <a id="shared-start-save"></a>Shared start save | **Prompt**, Always change, Always copy | Applies when a macro starts from the save you're editing. |
| <a id="combo-helper"></a>Combo helper | **On**, Off | The card shows the result; cells under the strip grade individual links. |
| <a id="match-sweet-sour-spot"></a>Match sweet/sour spot | On, **Off** | On: a link counts only if it lands the saved spot. |
| <a id="match-angle-and-deflection"></a>Match angle and deflection | On, **Off** | On: an aimed special must match the saved stick angle and deflection. |
| <a id="move-names"></a>Move names | On, **Off** | On: moves show their names. Off: the short names. |
| <a id="on-time-tolerance"></a>On-time tolerance | Exact, **1 frame**, 2 frames | How far from the recorded press still counts as on time. |
| <a id="after-an-attempt"></a>After an attempt | **Keep playing**, Load save state | Keep playing, or load the save state to retry from the same spot. |
| <a id="show-playback-indicator"></a>Show playback indicator | **On**, Off | On: shows which role is playing a recording. |
| <a id="playback-delay"></a>Playback delay | **None**, 10, 20, 30, 45, 60, 90, 120 frames | Frames to wait after the fighters are placed, before the first input. |

## Reset page to defaults

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/9d23e7edb9ab82fb931df76918656f3a3bf727bf" autoplay muted loop playsinline controls></video>
*A opens the reset question; A again confirms.* [Open the clip](../media/rc13-reset-page-recording.mp4)

| Setting | Values | What it does |
| --- | --- | --- |
| Reset page to defaults | A, then confirm | Restores saved settings and both Loop counts to 1; Replay capture stays. |

## Good to know

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/40b0c77852eda0c98019e0e187f0e44b183e117f" autoplay muted loop playsinline controls></video>

*The page on rc.17: the lists, then a replay's own screen.* [Open the clip](../media/tut-recording-page.mp4)

| If | Then |
| --- | --- |
| You press X or Y in the main lists | Neither changes defaults. [Captures](../guide/recording.md#crop) delete with Y. |
| You reset this page | Files, the bound save, active macros and the drill stay. |
| A combo or drill is too long | It is refused: 16 links or 16 steps at most. |
| You want older frame-strip frames | Hold R3 + D-pad Left to [scroll back](../guide/frame-strip.md#scroll-back) up to 30 s. |
