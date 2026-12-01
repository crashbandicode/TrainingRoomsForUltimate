# Recording in depth

From one saved match to drills: open its capture, make and preview a macro, then turn three moments into practice-game set-ups.

<!-- whole-match clip (dc-match; expected name tut-match-cpu-vs-cpu.mp4), long-form embed, no autoplay, no loop:
<video src="https://git.syntaxbyexample.com/intpa/TrainingRoomsForUltimate/media/blob/<id>" muted playsinline controls preload="metadata"></video>

*<caption: the whole match, rc.17, date>* [Open the clip](../media/tut-match-cpu-vs-cpu.mp4)

The match has a ledge situation at m:ss, a juggle at m:ss and an edge-guard at m:ss.
-->

## Open the saved match

<!-- clip slot: tut-match-in-tr.mp4 (Recording → Replays → Replay window → the capture) -->

| Step | What to do |
|---|---|
| 1 | With [Replay capture](../menu/recording.md#replay-capture) On, save the replay after the match. |
| 2 | In Training, open the menu and go to **Recording**. |
| 3 | Under **Replays**, choose **Replay window**, then the capture with A. |
| 4 | The [clip editor](../menu/recording.md#clip-editor-keys) opens with the playhead selected. |
| 5 | On a two-fighter capture, coloured scenario marks appear under the timeline. |

## Make a macro from the match

<!-- clip slot: tut-match-make-macro.mp4 -->

| Step | What to do |
|---|---|
| 1 | D-pad Up/Down picks the fighter whose inputs you keep. |
| 2 | Left/Right browses; L sets In and R sets Out at the playhead. |
| 3 | Y snaps a selected handle to a move start or end. |
| 4 | A names the new macro; the capture stays as it was. |
| 5 | Play it with its role's [Play chord](recording.md#set-active-and-the-play-chords). |

## Preview it

<!-- clip slot: tut-match-preview.mp4 (the editor while X previews) -->

| Step | What to do |
|---|---|
| 1 | A ZR tap picks where it plays: Player 1 or the CPU. |
| 2 | X plays the kept inputs from In to Out. |
| 3 | X or B stops it; B again closes the editor. |
| X is refused | Select In, press ZL+Y to snap to the move start, then X. |

## Watch the preview

<!-- clip slot: tut-match-preview-direct.mp4 (the preview itself, menu closed or cropped to the stage) -->

| Look at | What it tells you |
|---|---|
| The chosen side | Player 1 or the CPU plays the kept inputs. |
| After the last input | The game runs 60 more frames, so the last move finishes. |
| Move at … + …f setup | Preview starts from the snapped move's short setup. |

## Make a Ledge Trap scenario

<!-- clip slots: tut-ledge-trap-from-replay.mp4 (steps 1-5), tut-ledge-trap-setup-play.mp4 (steps 6-7) -->

![Two ways to make a saved set-up, and how one is played](../diagrams/saved-setups-flow.svg)

*From a placed start or a replay frame to Start.* [Open the diagram](../diagrams/saved-setups-flow.svg)

| Step | What to do |
|---|---|
| 1 | D-pad Up/Down: you play the fighter standing on stage. |
| 2 | Plus or Minus until the move line reads **Ledge trap · mark …**. |
| 3 | Or move the playhead with Left/Right to the ledge moment. |
| 4 | ZL+A or ZR+A (GameCube: Z+A) opens **Make drill set-up** with Ledge Trap selected. |
| 5 | A, then name it: it is saved first in Ledge Trap's **Saved set-ups**. |
| 6 | B closes the editor; open **Fighters & Stages**, then Ledge Trap. |
| 7 | **Saved set-ups**, A on the file, **Load**, then **Start**. |

## Make an edge-guard scenario

<!-- clip slot: tut-edge-guard-from-replay.mp4 -->

| Step | What to do |
|---|---|
| 1 | You play the fighter on stage, near the ledge the other fighter is off. |
| 2 | Step to an orange **Off stage** mark, then ZL+A or ZR+A. |
| 3 | Guard the Edge is selected; A, then name it. |
| 4 | Play it from [Guard the Edge](guard-the-edge.md)'s **Saved set-ups**: Load, then Start. |

## Make a juggle scenario

<!-- clip slot: tut-juggle-from-replay.mp4 -->

| Step | What to do |
|---|---|
| 1 | You play the fighter below; the other is in hitstun or falling above. |
| 2 | Step to a blue **Juggle** mark, then ZL+A or ZR+A. |
| 3 | Juggler is selected; A, then name it. |
| 4 | Play it from [Juggler](juggler.md)'s **Saved set-ups**: Load, then Start. |

## Good to know

| If | Then |
|---|---|
| No marks appear | The capture is from another stage, the stage is unreadable, or it isn't two fighters. |
| A game can't take the frame | The other fighter's place doesn't fit it, or no floor is under you. |
| Load shows a notice instead | A set-up loads only on the floor it was made on. |
| The percent looks wrong | A replay keeps no percent; the game's CPU percent is used (Juggler: 60). |
| You want the details | See [Saved set-ups](saved-setups.md#make-a-set-up-from-a-replay) and [Crop](recording.md#crop). |
