# Record, play and drill

## Make a take and play it back

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/d453edf50f07ca8179086134451c81dedd5b2cec" autoplay muted loop playsinline controls></video>

*P1 left, CPU right: record, then play. rc.17, 2026-12-01.* [Open the clip](../media/tut-record-play-p1-cpu.mp4)

| Goal | What to do |
|---|---|
| <a id='recording-a-macro-and-its-start-save'></a>Record | Default popup chord: ZR + D-pad Right. ZR selects Player/CPU. B closes. |
| Make the take | Record, perform moves, then Record again. [Chords](../menu/display-and-controls.md#button-chords). |
| <a id='set-active-and-the-play-chords'></a>Play | Select a macro for the role; its Play chord starts or stops it. |
| <a id='reading-the-lists'></a>Read the list | Green: active files; white: cursor; floppy: linked start save. |
| <a id='save-states-only-warp'></a>Start elsewhere | **Start save** Off plays from here; [Load](save-states.md) never plays inputs. |
| <a id='change-placement-and-the-replay-window'></a>Change starting positions | On the save, **Change placement** chooses spots, states and percents; confirm Preview. |
| Give one macro a separate start | Open **Change placement** from that macro and copy; copying the save leaves macros unchanged. |
| <a id='chains'></a>Play several takes | **+ New chain**: A numbers macros, R removes, X finishes, B cancels. |
| <a id='the-loop'></a>Repeat | Set [Loop](../menu/recording.md#loop) for the role; only the first pass warps. |
| <a id='fighter-mismatch'></a>Fighter Mismatch | Play/drill: keep, switch, B cancels. Clip: None, Just P1, Just CPU, [Both](../media/tut-fq-both.mp4). |
| <a id='the-pop-up'></a><a id='a-file-s-own-screen'></a>Manage a file | A acts immediately in the pop-up; on Recording, it opens the file. |

## Practise a combo or input drill

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/f0622590d952feb4fe7667af2784ac0390a2bd3c" autoplay muted loop playsinline controls></video>

*Drill: no contact. Combo: up tilts hit. rc.17, 2026-12-01.* [Open the clip](../media/tut-combo-vs-drill.mp4)

| Goal | What to do |
|---|---|
| <a id='practise-a-combo-or-cut-a-take'></a><a id='combos'></a><a id='getting-a-combo'></a>Drill recent hits | **Combos & Sequences → + Save last combo…**; name it and retry. |
| **Drill** | Fighter question: `filename > Recording`. |
| Turn a take into a drill | **Make combo**: linked hits become a combo; contactless inputs become a drill. |
| Nothing was saved | A lone hit or idle take saves nothing. |
| <a id='how-a-combo-is-graded'></a>Read the grade | Match the move and timed inputs; the [strip's TRUE verdict](frame-strip.md#link) isn't required. |
| <a id='input-drills'></a>Practise movement | **DRILLS → + Record drill…**. Record starts/stops. <video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/558d3c4e3acec6d629eea48e64de32b01139b4f9" autoplay muted loop playsinline controls></video><br> *Record, run, 1/1. v0.4.1, 2026-12-04.*<br> [Open the clip](../media/tut-input-drill-record.mp4) |
| Preview an input drill | X plays its take on Player 1; B stops. |
| <a id='sequences-and-the-one-drill'></a>Chain hit combos into a drill | **+ New sequence** numbers hit combos. A drop restarts at the first. |
| Share a combo | [Copy its JSON file](combos.md) without sharing the rest of your library. |

## Crop

<video width="640" src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/ddf6d085cd0f5b52f0733cefd6ebcf4f5c3c9eb3" autoplay muted loop playsinline controls></video>

*Browse a take before setting its crop handles.* [Open the clip](../media/tut-clip-playhead.mp4)

| Goal | What to do |
|---|---|
| Open the editor | **Crop** a file, or select a capture from **Replay window**. |
| Capture cannot open | Its screen says why until the next press. [Clip](../media/tut-make-refused.mp4) |
| Different capture fighters | ZL+L (P1), ZL+R (CPU) switch later or back. |
| Delete a match capture | Y on the capture **in the list** deletes without asking; exported clips stay. |
| Choose inputs to keep | On a two-sided capture, D-pad Up/Down picks the recorded fighter. |
| Change playback target | ZR alone switches Player 1/CPU and stops preview. |
| Browse a take | With no handle selected, Left/Right moves the playhead; Y seeks the nearest move. |
| <a id='scenario-marks'></a>Browse scenario marks | Two-fighter captures: Plus/Minus steps between marks, wrapping. [Clip](../media/tut-scenario-marks.mp4) [Close-up](../media/tut-scenario-marks-zoom.mp4) *rc.17, 2026-12-01* |
| Mark colours | Orange: off stage; blue: juggle; violet: ledge trap. |
| Drill a mark | ZL/ZR+A makes a [saved set-up](saved-setups.md#make-a-set-up-from-a-replay). |
| No scenario marks | “No scenario marks: another stage” [Clip](../media/tut-marks-other-stage.mp4), or “stage unreadable” |
| Cut at the playhead | After browsing, L makes this the first kept frame; R the last. |
| Adjust a cut | L selects In, R Out. Left/Right moves it; the same shoulder deselects. |
| Scrub faster | Hold Left/Right to accelerate; add ZL or ZR to start fast (GameCube: Z). |
| Snap selected handles ([Snap In on a macro](../media/tut-crop-snap.mp4)) | Y snaps In toward move starts or zero; Out includes move ends and take end. |
| If no move end is known | Out uses the next start or the end of the take. |
| Include a captured move's setup | Hold ZL or ZR (GameCube: Z), press Y, then release the modifier before previewing. |
| Compare Vault captures | From Latest, ZR + X swaps Previous and resets the cut. |
| Preview without saving | X previews macros and captures; X or B stops playback or its tail. [Clip](../media/tut-clip-x-preview.mp4) |
| Leave without saving | B closes the idle editor; both fighters return to their spots without sliding. |
| X refuses a mid-action capture | Select In, press ZL+Y (the hint) to snap to the move start, then X. |
| Keep the result | A names a new file; the original stays. Combos crop by link, drills by step. |
